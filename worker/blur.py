"""Face blur model (M6 v2, trained in culling-train): per-face class probabilities sharp / defocus / motion and a
directional measure of the blur. Optional: without `models/blur_cnn.onnx` the worker reports no `blur` field.

  blur_cnn.onnx  MobileNetV3-small, input "x" RGB 128x128 in [0, 1] (normalised inside the graph); outputs "cls"
                 (3 logits) and "sev8" (8x8 blur extent in face widths, unused here)
The crop is the face box plus 0.4 of its size on every side (reflected at the image border), squashed to 128x128,
from the 2048 px preview, exactly as in training. Faces narrower than MIN_W px get no model output (too small for
the training distribution).
"""
import os

import cv2
import numpy as np

SIZE = 128
MARGIN = 0.4
MIN_W = 90  # px at the 2048 preview scale


def direction_ratio(gray_face):
    """Anisotropy of the gradient structure tensor on the face (160x160): about 1-3 for defocus and normal faces,
    clearly higher for directional (motion) blur."""
    g = cv2.resize(gray_face, (160, 160), interpolation=cv2.INTER_AREA).astype(np.float32)
    gx = cv2.Sobel(g, cv2.CV_32F, 1, 0, ksize=3)
    gy = cv2.Sobel(g, cv2.CV_32F, 0, 1, ksize=3)
    a, b, c = float((gx * gx).mean()), float((gy * gy).mean()), float((gx * gy).mean())
    t = (a + b) / 2
    d = ((a - b) / 2) ** 2 + c * c
    return (t + d ** 0.5) / max(t - d ** 0.5, 1e-6)


class Blur:
    def __init__(self, models_dir):
        p = os.path.join(models_dir, "blur_cnn.onnx")
        self.net = cv2.dnn.readNetFromONNX(p) if os.path.isfile(p) else None

    @property
    def enabled(self):
        return self.net is not None

    @staticmethod
    def crop(img, box):
        H, W = img.shape[:2]
        x, y, w, h = box
        x0, y0, x1, y1 = int(x - MARGIN * w), int(y - MARGIN * h), int(x + (1 + MARGIN) * w), int(y + (1 + MARGIN) * h)
        p = [max(0, -y0), max(0, y1 - H), max(0, -x0), max(0, x1 - W)]
        im = cv2.copyMakeBorder(img, *p, cv2.BORDER_REFLECT) if any(p) else img
        return cv2.resize(im[y0 + p[0]:y1 + p[0], x0 + p[2]:x1 + p[2]], (SIZE, SIZE), interpolation=cv2.INTER_AREA)

    def probs(self, crops):
        x = np.stack([c[:, :, ::-1] for c in crops]).astype(np.float32).transpose(0, 3, 1, 2) / 255
        self.net.setInput(np.ascontiguousarray(x), "x")
        lg = self.net.forward("cls").astype(np.float64)
        e = np.exp(lg - lg.max(1, keepdims=True))
        return e / e.sum(1, keepdims=True)

    def analyze(self, img, boxes):
        """img: BGR preview; boxes: [x, y, w, h] in pixels. Returns one entry per box: None for small faces,
        else {"p": [sharp, defocus, motion], "dir": ratio}."""
        out = [None] * len(boxes)
        idx = [i for i, b in enumerate(boxes) if b[2] >= MIN_W]
        if not idx:
            return out
        P = self.probs([self.crop(img, boxes[i]) for i in idx])
        gray = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY)
        H, W = gray.shape
        for k, i in enumerate(idx):
            x, y, w, h = boxes[i]
            g = gray[max(0, int(y)):min(H, int(y + h)), max(0, int(x)):min(W, int(x + w))]
            out[i] = {"p": [round(float(v), 4) for v in P[k]], "dir": round(direction_ratio(g), 2)}
        return out
