"""Face analysis worker (phase 5). Protocol: JSON lines on stdin/stdout, one job = one line.

  -> {"id": 17, "path": "C:\\...\\preview\\17.jpg"}
  <- {"id": 17, "ok": true, "w": 2048, "h": 1536, "global_sharp": 212.4,
            "faces": [{"box": [x, y, w, h] (fractions 0..1), "score": 0.93, "lm": true,
                 "blink": [l, r], "smile": [l, r], "sharp": 187.0}], "ms": 90,
            "compo": {"rules": {"rule_of_thirds": 0.91, ...}, "score": 3.4, "subject": [x, y],
                      "horizon": [x0, y0, x1, y1] | null, "tilt": -1.2, "m5": 0.04}}
     ("compo" only when models/compo_cnn.onnx exists, "m5" only with models/suggest_app.json, see compo.py)
     each face may also carry "blur": {"p": [sharp, defocus, motion], "dir": 2.1} (only with models/blur_cnn.onnx
     and for faces >= 90 px wide, see blur.py)
  <- {"id": 17, "ok": false, "err": "file not found"}

Stdout is reserved for the protocol (libraries write to stderr). First line after start: {"ready": true}.
"""
import json
import os
import sys
import time

os.environ.setdefault("GLOG_minloglevel", "3")
os.environ.setdefault("TF_CPP_MIN_LOG_LEVEL", "3")

import cv2  # noqa: E402
import numpy as np  # noqa: E402

cv2.setNumThreads(1)

HERE = os.path.dirname(os.path.abspath(__file__))
YUNET = os.path.join(HERE, "models", "yunet.onnx")
LANDMARKER = os.path.join(HERE, "models", "face_landmarker.task")

DETECT_LONG = 1280      # long side of the image for YuNet
DETECT_THR = 0.7
MIN_FACE_W = 32         # px at the 2048 preview scale (corresponds to 40 px at 1/2 of the original)
CROP_MARGIN = 0.25
LM_SIZE = 384
SHARP_SIZE = 160
GLOBAL_LONG = 1296


def make_landmarker():
    import mediapipe as mp
    from mediapipe.tasks import python as mp_python
    from mediapipe.tasks.python import vision

    opts = vision.FaceLandmarkerOptions(
        base_options=mp_python.BaseOptions(model_asset_path=LANDMARKER),
        running_mode=vision.RunningMode.IMAGE,
        num_faces=1,
        output_face_blendshapes=True,
        min_face_detection_confidence=0.3,
        min_face_presence_confidence=0.3,
    )
    return mp, vision.FaceLandmarker.create_from_options(opts)


def lap_var(gray):
    return float(cv2.Laplacian(gray, cv2.CV_64F).var())


def shrink_long(img, long_side):
    h, w = img.shape[:2]
    m = max(h, w)
    if m <= long_side:
        return img, 1.0
    s = long_side / m
    return cv2.resize(img, (round(w * s), round(h * s)), interpolation=cv2.INTER_AREA), s


def blend(result):
    if not result.face_blendshapes:
        return None
    d = {c.category_name: c.score for c in result.face_blendshapes[0]}
    def g(k, default=0.0):
        return float(d.get(k, default))

    return (
        [g("eyeBlinkLeft"), g("eyeBlinkRight")],
        [g("mouthSmileLeft"), g("mouthSmileRight")],
    )


def analyze(path, detector_holder, mp, landmarker, composition=None, blur=None):
    img = cv2.imread(path, cv2.IMREAD_COLOR)
    if img is None:
        return {"ok": False, "err": "file not found" if not os.path.exists(path) else "cannot decode"}
    H, W = img.shape[:2]
    det_img, scale = shrink_long(img, DETECT_LONG)
    dh, dw = det_img.shape[:2]
    det = detector_holder["det"]
    det.setInputSize((dw, dh))
    _, found = det.detect(det_img)
    faces = []
    boxes = []  # accepted faces in pixels, for the composition step
    if found is not None:
        for row in found:
            x, y, w, h = (float(v) / scale for v in row[:4])
            score = float(row[14])
            if w < MIN_FACE_W or score < DETECT_THR:
                continue
            x0, y0 = max(0, int(x)), max(0, int(y))
            x1, y1 = min(W, int(x + w)), min(H, int(y + h))
            if x1 - x0 < 8 or y1 - y0 < 8:
                continue
            gray = cv2.cvtColor(img[y0:y1, x0:x1], cv2.COLOR_BGR2GRAY)
            sharp = lap_var(cv2.resize(gray, (SHARP_SIZE, SHARP_SIZE), interpolation=cv2.INTER_AREA))
            # crop with a margin for the landmarker
            mx, my = w * CROP_MARGIN, h * CROP_MARGIN
            cx0, cy0 = max(0, int(x - mx)), max(0, int(y - my))
            cx1, cy1 = min(W, int(x + w + mx)), min(H, int(y + h + my))
            crop = cv2.resize(img[cy0:cy1, cx0:cx1], (LM_SIZE, LM_SIZE), interpolation=cv2.INTER_AREA)
            rgb = cv2.cvtColor(crop, cv2.COLOR_BGR2RGB)
            res = landmarker.detect(mp.Image(image_format=mp.ImageFormat.SRGB, data=np.ascontiguousarray(rgb)))
            b = blend(res)
            boxes.append([x, y, w, h])
            faces.append(
                {
                    "box": [round(x / W, 5), round(y / H, 5), round(w / W, 5), round(h / H, 5)],
                    "score": round(score, 4),
                    "lm": b is not None,
                    "blink": [round(v, 4) for v in b[0]] if b else None,
                    "smile": [round(v, 4) for v in b[1]] if b else None,
                    "sharp": round(sharp, 2),
                }
            )
    if blur is not None and blur.enabled and boxes:
        try:
            for f, b in zip(faces, blur.analyze(img, boxes)):
                if b is not None:
                    f["blur"] = b
        except Exception as e:  # extra information: a failure must not lose the face analysis
            print(f"blur failed for {path}: {type(e).__name__}: {e}", file=sys.stderr, flush=True)
    g, _ = shrink_long(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), GLOBAL_LONG)
    out = {"ok": True, "w": W, "h": H, "global_sharp": round(lap_var(g), 2), "faces": faces}
    if composition is not None and composition.enabled:
        try:
            out["compo"] = composition.analyze(img, boxes)
        except Exception as e:  # composition is extra information: a failure must not lose the face analysis
            print(f"compo failed for {path}: {type(e).__name__}: {e}", file=sys.stderr, flush=True)
    return out


def main():
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
    det = cv2.FaceDetectorYN.create(YUNET, "", (320, 320), DETECT_THR, 0.3, 5000)
    holder = {"det": det}
    mp, landmarker = make_landmarker()
    from compo import Composition

    from blur import Blur

    composition = Composition(os.path.join(HERE, "models"))
    blur = Blur(os.path.join(HERE, "models"))
    print(json.dumps({"ready": True, "compo": composition.enabled, "m5": composition.m5 is not None, "blur": blur.enabled}), flush=True)
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        job_id = None
        try:
            job = json.loads(line)
            job_id = job.get("id")
            t0 = time.perf_counter()
            out = analyze(job["path"], holder, mp, landmarker, composition, blur)
            out["id"] = job_id
            out["ms"] = int((time.perf_counter() - t0) * 1000)
            text = json.dumps(out, ensure_ascii=False)  # serialization is inside try too: an error = an ok:false reply
        except Exception as e:  # never break the loop because of a single photo
            text = json.dumps({"id": job_id, "ok": False, "err": f"{type(e).__name__}: {e}"}, ensure_ascii=False)
        print(text, flush=True)


if __name__ == "__main__":
    main()
