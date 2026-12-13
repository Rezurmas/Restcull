"""Rebuilds the ONNX models of the Rust engine (worker/models/*.onnx) from their upstream files.

Needs Python 3.12 with: tf2onnx onnx onnxruntime numpy tensorflow-cpu  (see docs/ENGINE.md).
  python tools/convert_models.py <face_landmarker.task> <yunet.onnx> <output folder>
"""
import subprocess
import sys
import zipfile
from pathlib import Path

import onnx


def main(task: str, yunet: str, out: str) -> None:
    out_dir = Path(out)
    out_dir.mkdir(parents=True, exist_ok=True)
    tmp = out_dir / "_task"
    with zipfile.ZipFile(task) as z:
        z.extractall(tmp)
    # MediaPipe's face_landmarker.task is a zip of three TFLite models
    for src, dst in [
        ("face_detector.tflite", "blazeface.onnx"),
        ("face_landmarks_detector.tflite", "face_landmarks.onnx"),
        ("face_blendshapes.tflite", "face_blendshapes.onnx"),
    ]:
        subprocess.run(
            [sys.executable, "-m", "tf2onnx.convert", "--tflite", str(tmp / src), "--output", str(out_dir / dst), "--opset", "17"],
            check=True,
        )
    # YuNet ships with a fixed 640x640 input; its reshapes use -1 and its resizes use scales, so the spatial size can be
    # made dynamic (the engine feeds the image padded to a multiple of 32, like OpenCV's FaceDetectorYN does)
    m = onnx.load(yunet)
    dims = m.graph.input[0].type.tensor_type.shape.dim
    dims[2].dim_param, dims[3].dim_param = "h", "w"
    for o in m.graph.output:
        for d in o.type.tensor_type.shape.dim:
            d.Clear()
    del m.graph.value_info[:]
    onnx.save(m, out_dir / "yunet_dyn.onnx")
    for p in tmp.iterdir():
        p.unlink()
    tmp.rmdir()


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
