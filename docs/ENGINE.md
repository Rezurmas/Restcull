# Analysis engines

Face analysis (faces, eye blink, smile, face sharpness, global sharpness) runs on the 2048 px previews.

* **python** (default): `worker/analyze.py`, OpenCV YuNet + MediaPipe Face Landmarker, one process per job slot.
* **rust** (`Restcull.exe --engine rust`): `src/engine.rs`, in-process ONNX Runtime (`ort`), no Python, no first-run
  environment download. Same input, same output (`worker::Analysis`), same database rows.

## Models (`worker/models`)

| File | Origin | Used for |
|---|---|---|
| `yunet.onnx` | OpenCV Zoo YuNet (MIT) | Python engine |
| `face_landmarker.task` | MediaPipe (Apache-2.0) | Python engine |
| `yunet_dyn.onnx` | `yunet.onnx` with a dynamic input size | face boxes |
| `blazeface.onnx` | `face_detector.tflite` from the `.task`, converted | face + eye line inside the crop |
| `face_landmarks.onnx` | `face_landmarks_detector.tflite`, converted | 478 landmarks |
| `face_blendshapes.onnx` | `face_blendshapes.tflite`, converted | 52 blendshapes (blink, smile) |

Rebuild with `tools/convert_models.py`. Verified: the converted blendshapes model reproduces MediaPipe's blink values
to 2e-6 when given MediaPipe's own landmarks; YuNet with the dynamic size decodes to the same boxes as OpenCV.

## Pipeline (mirrors MediaPipe's graph)

YuNet (1280 px long side) -> crop with a 25 % margin, 384 px -> BlazeFace on the crop (box + eye keypoints, eye line =
rotation) -> rotated square window (`ROI_SCALE` x box) at 256 px -> landmarks -> the 146 landmark subset -> blendshapes
(`eyeBlinkLeft/Right`, `mouthSmileLeft/Right`).

## Checking it against the Python engine

```
restcull --engine-compare --db <db> --cache <cache> --procs 6
```

runs the Rust engine on the previews the Python worker already analysed and prints the face match, the eye-flag
agreement (open / maybe / closed / unknown, as `rank.rs` computes it from the mean of both eyes), the mean blink
difference and photos/s. `RC_ROI_SCALE`, `RC_ROI_SHIFT`, `RC_DETECT_MIN`, `RC_PRESENCE_MIN` override the tunables
in `engine.rs` for experiments; `RC_DEBUG=1` prints the intermediate scores.

## RAW files without an embedded preview

Still decoded by `worker/rawdec.py` (LibRaw through rawpy), so the Python environment is only needed for those files.
Options for dropping it: the `rawler` crate (pure Rust, many cameras, quality varies) or LibRaw through FFI
(same decoder as today, needs a C++ build step). Decision pending a test on the user's cameras.
