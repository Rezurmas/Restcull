"""Composition analysis for the worker: a composition CNN (12 rules + a 1..5 score), the subject point, the horizon
line, and the M5 suggestion score. The models are trained in the separate culling-train workspace and are optional:
without `models/compo_cnn.onnx` the worker reports no composition, without `models/suggest_app.json` no M5 score.

  compo_cnn.onnx    EfficientNet-B0, input RGB 256x256 (squashed), ImageNet mean/std; outputs rule logits + score
  suggest_app.json  LightGBM trees as flat arrays (see `M5.predict`); inputs: 12 rule probabilities, the score,
                    the face count and the largest face's area fraction
"""
import json
import math
import os

import cv2
import numpy as np

RULES = ["rule_of_thirds", "golden_ratio", "center", "horizontal", "vertical", "diagonal", "curved", "triangle",
         "symmetric", "pattern", "vanishing_point", "fill_the_frame"]
SIZE = 256
MEAN = np.array([0.485, 0.456, 0.406], np.float32)
STD = np.array([0.229, 0.224, 0.225], np.float32)
LONG = 512  # long side for the line and saliency detectors


class M5:
    """LightGBM regression trees: node i splits on f[i] at t[i] (x <= t -> l[i], else r[i]); a child < 0 is the
    leaf ~child with value v[~child]. Prediction = sum over trees."""

    def __init__(self, path):
        d = json.load(open(path, encoding="utf-8"))
        self.features = d["features"]
        self.trees = [(tr["f"], tr["t"], tr["l"], tr["r"], tr["v"]) for tr in d["trees"]]

    def predict(self, x):
        s = 0.0
        for f, t, l, r, v in self.trees:
            i = 0
            while i >= 0:
                i = l[i] if x[f[i]] <= t[i] else r[i]
            s += v[~i]
        return s


class Composition:
    def __init__(self, models_dir):
        cnn = os.path.join(models_dir, "compo_cnn.onnx")
        m5 = os.path.join(models_dir, "suggest_app.json")
        self.net = cv2.dnn.readNetFromONNX(cnn) if os.path.isfile(cnn) else None
        self.m5 = M5(m5) if self.net is not None and os.path.isfile(m5) else None

    @property
    def enabled(self):
        return self.net is not None

    def cnn(self, img):
        x = cv2.resize(img, (SIZE, SIZE), interpolation=cv2.INTER_AREA)[:, :, ::-1].astype(np.float32) / 255
        x = (x - MEAN) / STD
        self.net.setInput(np.ascontiguousarray(x.transpose(2, 0, 1)[None]), "img")
        r, s = self.net.forward(["rules", "score"])
        return 1 / (1 + np.exp(-r[0].astype(np.float64))), float(np.ravel(s)[0])

    def analyze(self, img, faces):
        """img: BGR; faces: list of [x, y, w, h] in pixels of img (the worker's accepted faces)."""
        H, W = img.shape[:2]
        probs, score = self.cnn(img)
        small = _small(img)
        out = {
            "rules": {k: round(float(p), 4) for k, p in zip(RULES, probs)},
            "score": round(score, 3),
            "subject": [round(v, 4) for v in subject(small, faces, W, H)],
            "horizon": None,
        }
        hz = horizon(cv2.cvtColor(small, cv2.COLOR_BGR2GRAY))
        if hz is not None:
            out["horizon"] = [round(v, 4) for v in hz[0]]
            out["tilt"] = round(hz[1], 2)
        if self.m5 is not None:
            area = max((f[2] * f[3] / (W * H) for f in faces), default=0.0)
            x = [*probs, score, float(len(faces)), area]
            out["m5"] = round(self.m5.predict(x), 5)
        return out


def _small(img):
    h, w = img.shape[:2]
    s = LONG / max(h, w)
    return cv2.resize(img, (max(1, round(w * s)), max(1, round(h * s))), interpolation=cv2.INTER_AREA)


def saliency(img):
    """Spectral-residual saliency (Hou & Zhang 2007) on a 64 px image, per Lab channel, scaled back up."""
    h, w = img.shape[:2]
    lab = cv2.cvtColor(cv2.resize(img, (64, 64), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2Lab).astype(np.float32)
    acc = np.zeros((64, 64), np.float32)
    for c in range(3):
        f = np.fft.fft2(lab[:, :, c])
        amp, ph = np.log(np.abs(f) + 1e-6), np.angle(f)
        res = amp - cv2.blur(amp, (3, 3))
        acc += np.abs(np.fft.ifft2(np.exp(res + 1j * ph))).astype(np.float32) ** 2
    acc = cv2.GaussianBlur(acc, (0, 0), 2.5)
    acc /= acc.max() + 1e-9
    return cv2.resize(acc, (w, h), interpolation=cv2.INTER_LINEAR)


def subject(small, faces, W, H):
    """The main subject as fractions (x, y): eye level of the largest face, else the strongest salient blob."""
    if faces:
        f = max(faces, key=lambda b: b[2] * b[3])
        return (f[0] + f[2] / 2) / W, (f[1] + f[3] * 0.4) / H
    sal = saliency(small)
    h, w = sal.shape
    m = (sal >= np.quantile(sal, 0.92)).astype(np.uint8)
    n, lab, _, cen = cv2.connectedComponentsWithStats(m)
    if n <= 1:
        return 0.5, 0.5
    k = 1 + int(np.argmax([(sal[lab == i]).sum() for i in range(1, n)]))
    return float(cen[k][0]) / w, float(cen[k][1]) / h


def horizon(gray):
    """The longest near-horizontal line (within 10 degrees, at least 45 % of the width), extended across the frame.
    Returns ([x0, y0, x1, y1] as fractions, tilt in degrees; positive = the right side lower) or None."""
    h, w = gray.shape
    lines = cv2.createLineSegmentDetector().detect(gray)[0]
    if lines is None:
        return None
    s = lines.reshape(-1, 4)
    L = np.hypot(s[:, 2] - s[:, 0], s[:, 3] - s[:, 1])
    ang = np.degrees(np.abs(np.arctan2(s[:, 3] - s[:, 1], s[:, 2] - s[:, 0]))) % 180
    ang = np.minimum(ang, 180 - ang)
    keep = (ang < 10) & (L > 0.45 * w)
    if not keep.any():
        return None
    x1, y1, x2, y2 = s[keep][int(np.argmax(L[keep]))]
    if x2 < x1:
        x1, y1, x2, y2 = x2, y2, x1, y1
    k = (y2 - y1) / max(x2 - x1, 1e-6)
    y_left, y_right = y1 - k * x1, y1 + k * (w - x1)
    tilt = math.degrees(math.atan2(y2 - y1, x2 - x1))
    return [0.0, float(y_left / h), 1.0, float(y_right / h)], float(tilt)
