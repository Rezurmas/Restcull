//! In-process face analysis (ONNX Runtime), the Rust replacement of `worker/analyze.py`. Same input (the 2048 px preview)
//! and the same output (`worker::Analysis`), so the rest of the pipeline does not change. Selected with `--engine rust`.
//!
//! Pipeline, per photo: YuNet (face boxes) -> per face a crop with a margin (384 px) -> BlazeFace inside the crop
//! (eye line = rotation) -> a rotated 256 px window -> Face Mesh (478 landmarks) -> the 146 landmark subset ->
//! Blendshapes (eyeBlinkLeft/Right, mouthSmileLeft/Right). The models are the ones inside MediaPipe's
//! `face_landmarker.task` converted to ONNX (see worker/models/README.txt), the stages mirror MediaPipe's own graph.
use crate::worker::{Analysis, FaceOut};
use fast_image_resize::{
    images::Image as FrImage, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
};
use ort::{environment::Environment, session::Session, value::Tensor};
use std::{
    path::Path,
    sync::OnceLock,
};
use turbojpeg::{Decompressor, Image, PixelFormat};

const DETECT_LONG_DEFAULT: usize = 1280; // long side of the image for YuNet
const DETECT_THR: f32 = 0.7;
const NMS_IOU: f32 = 0.3;
const MIN_FACE_W: f64 = 32.0; // px at the 2048 preview scale
const CROP_MARGIN: f64 = 0.25;
const LM_SIZE: usize = 384;
const SHARP_SIZE: usize = 160;
const GLOBAL_LONG: usize = 1296;
/// ROI of the landmark stage relative to the BlazeFace box: MediaPipe's own values (they also agreed best with the Python
/// worker on the test photos once the weighted NMS below is used).
const ROI_SCALE_DEFAULT: f64 = 1.5;
const ROI_SHIFT_Y_DEFAULT: f64 = 0.0;
const FACE_DETECT_MIN_DEFAULT: f32 = 0.3;
const FACE_PRESENCE_MIN_DEFAULT: f32 = 0.3;

/// Tunables; `RC_*` environment variables override them for experiments (the compare tool).
fn tune(name: &str, default: f64) -> f64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}
fn detect_long() -> usize { static V: OnceLock<usize> = OnceLock::new(); *V.get_or_init(|| tune("RC_DETECT_LONG", DETECT_LONG_DEFAULT as f64) as usize) }
fn debug() -> bool { static V: OnceLock<bool> = OnceLock::new(); *V.get_or_init(|| std::env::var_os("RC_DEBUG").is_some()) }
fn roi_scale() -> f64 { static V: OnceLock<f64> = OnceLock::new(); *V.get_or_init(|| tune("RC_ROI_SCALE", ROI_SCALE_DEFAULT)) }
fn roi_shift_y() -> f64 { static V: OnceLock<f64> = OnceLock::new(); *V.get_or_init(|| tune("RC_ROI_SHIFT", ROI_SHIFT_Y_DEFAULT)) }
fn face_detect_min() -> f32 { static V: OnceLock<f32> = OnceLock::new(); *V.get_or_init(|| tune("RC_DETECT_MIN", FACE_DETECT_MIN_DEFAULT as f64) as f32) }
fn face_presence_min() -> f32 { static V: OnceLock<f32> = OnceLock::new(); *V.get_or_init(|| tune("RC_PRESENCE_MIN", FACE_PRESENCE_MIN_DEFAULT as f64) as f32) }

/// Landmark indices fed to the blendshapes model (MediaPipe `kLandmarksSubsetIdxs`).
const SUBSET: [usize; 146] = [
    0, 1, 4, 5, 6, 7, 8, 10, 13, 14, 17, 21, 33, 37, 39, 40, 46, 52, 53, 54, 55, 58, 61, 63, 65, 66, 67, 70, 78, 80, 81,
    82, 84, 87, 88, 91, 93, 95, 103, 105, 107, 109, 127, 132, 133, 136, 144, 145, 146, 148, 149, 150, 152, 153, 154, 155,
    157, 158, 159, 160, 161, 162, 163, 168, 172, 173, 176, 178, 181, 185, 191, 195, 197, 234, 246, 249, 251, 263, 267,
    269, 270, 276, 282, 283, 284, 285, 288, 291, 293, 295, 296, 297, 300, 308, 310, 311, 312, 314, 317, 318, 321, 323,
    324, 332, 334, 336, 338, 356, 361, 362, 365, 373, 374, 375, 377, 378, 379, 380, 381, 382, 384, 385, 386, 387, 388,
    389, 390, 397, 398, 400, 402, 405, 409, 415, 454, 466, 468, 469, 470, 471, 472, 473, 474, 475, 476, 477,
];
const BLINK_L: usize = 9;
const BLINK_R: usize = 10;
const SMILE_L: usize = 44;
const SMILE_R: usize = 45;

fn environment() -> Result<Environment, String> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| ort::init().build().map_err(|e| e.to_string())).clone()
}

/// Time spent per stage, in microseconds, summed over all threads (printed by the compare tool).
pub static STAGE_US: [std::sync::atomic::AtomicU64; 8] = [const { std::sync::atomic::AtomicU64::new(0) }; 8];
const STAGES: [&str; 8] = ["decode", "yunet+resize", "face sharp/crop", "blaze", "warp", "landmarks", "blendshapes", "global sharp"];
fn lap(stage: usize, t: &mut std::time::Instant) {
    let now = std::time::Instant::now();
    STAGE_US[stage].fetch_add(now.duration_since(*t).as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    *t = now;
}

pub struct Engine {
    yunet: Session,
    blaze: Session,
    landmarks: Session,
    blend: Session,
    resizer: Resizer,
    anchors: Vec<[f32; 2]>,
}

fn load(env: &Environment, dir: &Path, name: &str) -> Result<Session, String> {
    Session::builder(env)
        .map_err(|e| e.to_string())?
        // one thread per session: the analysis runs several photos in parallel instead
        .with_intra_threads(1)
        .map_err(|e| e.to_string())?
        .commit_from_file(dir.join(name))
        .map_err(|e| format!("{name}: {e}"))
}

/// Are the ONNX models present in `dir` (the `models` folder of the worker)?
pub fn models_present(dir: &Path) -> bool {
    ["yunet_dyn.onnx", "blazeface.onnx", "face_landmarks.onnx", "face_blendshapes.onnx"]
        .iter()
        .all(|n| dir.join(n).is_file())
}

impl Engine {
    pub fn new(models: &Path) -> Result<Engine, String> {
        let env = environment()?;
        Ok(Engine {
            yunet: load(&env, models, "yunet_dyn.onnx")?,
            blaze: load(&env, models, "blazeface.onnx")?,
            landmarks: load(&env, models, "face_landmarks.onnx")?,
            blend: load(&env, models, "face_blendshapes.onnx")?,
            resizer: Resizer::new(),
            anchors: blaze_anchors(),
        })
    }

    /// Analyses one preview JPEG. Errors are data errors of this photo (the engine stays usable).
    pub fn analyze(&mut self, path: &Path) -> Result<Analysis, String> {
        let mut t = std::time::Instant::now();
        let data = std::fs::read(path).map_err(|e| {
            if path.exists() { format!("cannot read: {e}") } else { "file not found".into() }
        })?;
        let mut d = Decompressor::new().map_err(|e| e.to_string())?;
        let h = d.read_header(&data).map_err(|_| "cannot decode".to_string())?;
        let (w, hh) = (h.width, h.height);
        // the preview is the app's own ~2k JPEG; a header that claims more is a damaged or foreign file (and `vec!` would abort the process)
        if w == 0 || hh == 0 || w > 16384 || hh > 16384 || w * hh > 64_000_000 {
            return Err("image too large".into());
        }
        let mut img = Image {
            pixels: vec![0u8; 3 * w * hh],
            width: w,
            pitch: 3 * w,
            height: hh,
            format: PixelFormat::RGB,
        };
        d.decompress(&data, img.as_deref_mut()).map_err(|_| "cannot decode".to_string())?;
        let rgb = img.pixels;
        lap(0, &mut t);

        let faces = self.detect_faces(&rgb, w, hh)?;
        lap(1, &mut t);
        let mut out = Vec::new();
        for f in faces {
            let (x, y, fw, fh) = (f[0], f[1], f[2], f[3]);
            if fw < MIN_FACE_W {
                continue;
            }
            let (x0, y0) = ((x.max(0.0) as usize), (y.max(0.0) as usize));
            let (x1, y1) = (((x + fw) as usize).min(w), ((y + fh) as usize).min(hh));
            if x1 < x0 + 8 || y1 < y0 + 8 {
                continue;
            }
            let sharp = self.face_sharpness(&rgb, w, (x0, y0, x1, y1))?;
            // crop with a margin for the landmark stage
            let (mx, my) = (fw * CROP_MARGIN, fh * CROP_MARGIN);
            let cx0 = ((x - mx).max(0.0)) as usize;
            let cy0 = ((y - my).max(0.0)) as usize;
            let cx1 = (((x + fw + mx) as usize).min(w)).max(cx0 + 1);
            let cy1 = (((y + fh + my) as usize).min(hh)).max(cy0 + 1);
            let crop = crop_rgb(&rgb, w, (cx0, cy0, cx1, cy1));
            let crop = self.resize_rgb(crop, cx1 - cx0, cy1 - cy0, LM_SIZE, LM_SIZE)?;
            lap(2, &mut t);
            let b = self.blendshapes(&crop)?;
            t = std::time::Instant::now();
            out.push(FaceOut {
                box_: Some(vec![x / w as f64, y / hh as f64, fw / w as f64, fh / hh as f64]),
                score: Some(f[4]),
                lm: Some(b.is_some()),
                blink: b.map(|v| vec![v[0] as f64, v[1] as f64]),
                smile: b.map(|v| vec![v[2] as f64, v[3] as f64]),
                sharp: Some(sharp),
                blur: None, // the face blur model runs only in the Python worker
            });
        }
        let mut t = std::time::Instant::now();
        let gray = gray_of(&rgb);
        let (gw, gh) = fit(w, hh, GLOBAL_LONG);
        let g = if (gw, gh) == (w, hh) { gray } else { self.resize_gray(gray, w, hh, gw, gh)? };
        let global_sharp = laplacian_var(&g, gw, gh);
        lap(7, &mut t);
        Ok(Analysis { global_sharp, faces: out, compo: None }) // no composition step in the Rust engine yet
    }

    fn resize_rgb(&mut self, src: Vec<u8>, sw: usize, sh: usize, dw: usize, dh: usize) -> Result<Vec<u8>, String> {
        if (sw, sh) == (dw, dh) {
            return Ok(src);
        }
        let s = FrImage::from_vec_u8(sw as u32, sh as u32, src, PixelType::U8x3).map_err(|e| e.to_string())?;
        let mut d = FrImage::new(dw as u32, dh as u32, PixelType::U8x3);
        // like cv2.INTER_AREA: a box average when shrinking, bilinear when enlarging
        let alg = if dw <= sw && dh <= sh { FilterType::Box } else { FilterType::Bilinear };
        self.resizer
            .resize(&s, &mut d, &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(alg)))
            .map_err(|e| e.to_string())?;
        Ok(d.into_vec())
    }

    fn resize_gray(&mut self, src: Vec<u8>, sw: usize, sh: usize, dw: usize, dh: usize) -> Result<Vec<u8>, String> {
        let s = FrImage::from_vec_u8(sw as u32, sh as u32, src, PixelType::U8).map_err(|e| e.to_string())?;
        let mut d = FrImage::new(dw as u32, dh as u32, PixelType::U8);
        let alg = if dw <= sw && dh <= sh { FilterType::Box } else { FilterType::Bilinear };
        self.resizer
            .resize(&s, &mut d, &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(alg)))
            .map_err(|e| e.to_string())?;
        Ok(d.into_vec())
    }

    fn face_sharpness(&mut self, rgb: &[u8], w: usize, r: (usize, usize, usize, usize)) -> Result<f64, String> {
        let (x0, y0, x1, y1) = r;
        let crop = crop_rgb(rgb, w, r);
        let g = gray_of(&crop);
        let g = self.resize_gray(g, x1 - x0, y1 - y0, SHARP_SIZE, SHARP_SIZE)?;
        Ok(laplacian_var(&g, SHARP_SIZE, SHARP_SIZE))
    }

    /// YuNet on the image shrunk to `DETECT_LONG`: boxes (x, y, w, h, score) in the pixels of the original.
    fn detect_faces(&mut self, rgb: &[u8], w: usize, h: usize) -> Result<Vec<[f64; 5]>, String> {
        let (dw, dh) = fit(w, h, detect_long());
        let small = if (dw, dh) == (w, h) { rgb.to_vec() } else { self.resize_rgb(rgb.to_vec(), w, h, dw, dh)? };
        let scale = dw as f64 / w as f64;
        let (pw, ph) = (dw.div_ceil(32) * 32, dh.div_ceil(32) * 32);
        // BGR, 0..255, planar, zero padded to a multiple of 32 (what OpenCV's FaceDetectorYN feeds the network)
        let mut x = vec![0f32; 3 * pw * ph];
        for yy in 0..dh {
            for xx in 0..dw {
                let p = (yy * dw + xx) * 3;
                let o = yy * pw + xx;
                x[o] = small[p + 2] as f32;
                x[pw * ph + o] = small[p + 1] as f32;
                x[2 * pw * ph + o] = small[p] as f32;
            }
        }
        let t = Tensor::from_array(([1usize, 3, ph, pw], x)).map_err(|e| e.to_string())?;
        let outs = self.yunet.run(ort::inputs![t]).map_err(|e| e.to_string())?;
        let mut cand: Vec<Cand> = Vec::new();
        for st in [8usize, 16, 32] {
            let get = |name: String| -> Result<Vec<f32>, String> {
                let (_, d) = outs[name.as_str()].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
                Ok(d.to_vec())
            };
            let (cls, obj) = (get(format!("cls_{st}"))?, get(format!("obj_{st}"))?);
            let (bb, kp) = (get(format!("bbox_{st}"))?, get(format!("kps_{st}"))?);
            yunet_decode(&cls, &obj, &bb, &kp, pw / st, st, DETECT_THR, &mut cand);
        }
        let keep = nms(cand, NMS_IOU);
        Ok(keep
            .into_iter()
            .map(|c| [c.x as f64 / scale, c.y as f64 / scale, c.w as f64 / scale, c.h as f64 / scale, c.score as f64])
            .collect())
    }

    /// The landmark stage for one 384 px RGB crop of a face: [blinkL, blinkR, smileL, smileR], or None when the stages
    /// do not find a face in it (MediaPipe returns no result then).
    fn blendshapes(&mut self, crop: &[u8]) -> Result<Option<[f32; 4]>, String> {
        // BlazeFace on the crop, 128 px, -1..1
        let mut tm = std::time::Instant::now();
        // MediaPipe samples the 128 px input bilinearly (no averaging of the skipped pixels, unlike an area resize)
        let small = resize_bilinear(crop, LM_SIZE, LM_SIZE, 128, 128);
        let x: Vec<f32> = small.iter().map(|&v| (v as f32 - 127.5) / 127.5).collect();
        let t = Tensor::from_array(([1usize, 128, 128, 3], x)).map_err(|e| e.to_string())?;
        let outs = self.blaze.run(ort::inputs![t]).map_err(|e| e.to_string())?;
        let (_, reg) = outs["regressors"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let (_, cls) = outs["classificators"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let Some(face) = blaze_best(reg, cls, &self.anchors, face_detect_min()) else { return Ok(None) };
        drop(outs);
        if debug() { eprintln!("dbg blaze {:.3}", face.score); }
        if face.score < face_detect_min() {
            return Ok(None);
        }
        lap(3, &mut tm);
        let roi = face_roi(&face, LM_SIZE as f64, LM_SIZE as f64);
        let win = warp_window(crop, LM_SIZE, LM_SIZE, &roi);
        lap(4, &mut tm);
        let t = Tensor::from_array(([1usize, 256, 256, 3], win)).map_err(|e| e.to_string())?;
        let outs = self.landmarks.run(ort::inputs![t]).map_err(|e| e.to_string())?;
        let (_, lm) = outs["Identity"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let (_, pres) = outs["Identity_1"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        if lm.len() < 478 * 3 || pres.is_empty() || { if debug() { eprintln!("dbg presence {:.3}", sigmoid(pres[0])); } sigmoid(pres[0]) < face_presence_min() } {
            return Ok(None);
        }
        lap(5, &mut tm);
        // landmarks (pixels of the 256 px window) -> pixels of the crop
        let mut pts = vec![0f32; 146 * 2];
        for (i, &k) in SUBSET.iter().enumerate() {
            let (px, py) = roi.window_to_source(lm[3 * k] as f64, lm[3 * k + 1] as f64);
            pts[2 * i] = (px / LM_SIZE as f64) as f32;
            pts[2 * i + 1] = (py / LM_SIZE as f64) as f32;
        }
        drop(outs);
        let t = Tensor::from_array(([1usize, 146, 2], pts)).map_err(|e| e.to_string())?;
        let outs = self.blend.run(ort::inputs![t]).map_err(|e| e.to_string())?;
        let (_, b) = outs[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        if b.len() < 52 {
            return Ok(None);
        }
        lap(6, &mut tm);
        Ok(Some([b[BLINK_L], b[BLINK_R], b[SMILE_L], b[SMILE_R]]))
    }
}

/// Point-sampled bilinear resize of an RGB image (OpenCV's INTER_LINEAR / MediaPipe's image-to-tensor), no antialiasing.
pub fn resize_bilinear(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh * 3];
    let (fx, fy) = (sw as f32 / dw as f32, sh as f32 / dh as f32);
    for y in 0..dh {
        let sy = ((y as f32 + 0.5) * fy - 0.5).max(0.0);
        let y0 = (sy.floor() as usize).min(sh - 1);
        let y1 = (y0 + 1).min(sh - 1);
        let wy = sy - y0 as f32;
        for x in 0..dw {
            let sx = ((x as f32 + 0.5) * fx - 0.5).max(0.0);
            let x0 = (sx.floor() as usize).min(sw - 1);
            let x1 = (x0 + 1).min(sw - 1);
            let wx = sx - x0 as f32;
            for c in 0..3 {
                let p = |yy: usize, xx: usize| src[(yy * sw + xx) * 3 + c] as f32;
                let top = p(y0, x0) * (1.0 - wx) + p(y0, x1) * wx;
                let bot = p(y1, x0) * (1.0 - wx) + p(y1, x1) * wx;
                out[(y * dw + x) * 3 + c] = (top * (1.0 - wy) + bot * wy + 0.5) as u8;
            }
        }
    }
    out
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-100.0, 100.0)).exp())
}

fn fit(w: usize, h: usize, long: usize) -> (usize, usize) {
    let m = w.max(h);
    if m <= long {
        return (w, h);
    }
    let s = long as f64 / m as f64;
    (((w as f64 * s).round() as usize).max(1), ((h as f64 * s).round() as usize).max(1))
}

fn crop_rgb(rgb: &[u8], w: usize, r: (usize, usize, usize, usize)) -> Vec<u8> {
    let (x0, y0, x1, y1) = r;
    let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
    for y in y0..y1 {
        out.extend_from_slice(&rgb[(y * w + x0) * 3..(y * w + x1) * 3]);
    }
    out
}

/// OpenCV's BGR2GRAY in fixed point.
fn gray_of(rgb: &[u8]) -> Vec<u8> {
    rgb.chunks_exact(3)
        .map(|p| ((p[0] as u32 * 4899 + p[1] as u32 * 9617 + p[2] as u32 * 1868 + 8192) >> 14) as u8)
        .collect()
}

/// Variance of the Laplacian (3x3, reflect-101 border), the sharpness measure of the Python worker.
pub fn laplacian_var(g: &[u8], w: usize, h: usize) -> f64 {
    if w < 2 || h < 2 {
        return 0.0;
    }
    let refl = |i: isize, n: usize| -> usize {
        let n = n as isize;
        let i = if i < 0 { -i } else { i };
        (if i >= n { 2 * n - 2 - i } else { i }) as usize
    };
    let (mut sum, mut sum2) = (0f64, 0f64);
    for y in 0..h {
        let (ya, yb) = (refl(y as isize - 1, h), refl(y as isize + 1, h));
        for x in 0..w {
            let (xa, xb) = (refl(x as isize - 1, w), refl(x as isize + 1, w));
            let l = g[ya * w + x] as f64 + g[yb * w + x] as f64 + g[y * w + xa] as f64 + g[y * w + xb] as f64
                - 4.0 * g[y * w + x] as f64;
            sum += l;
            sum2 += l * l;
        }
    }
    let n = (w * h) as f64;
    (sum2 / n - (sum / n) * (sum / n)).max(0.0)
}

// ---------------------------------------------------------------- YuNet

#[derive(Clone, Copy, Debug)]
pub struct Cand {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
}

/// Decodes one YuNet output scale (`stride`) into boxes with score >= `thr` (priors are the grid cells).
#[allow(clippy::too_many_arguments)]
pub fn yunet_decode(
    cls: &[f32],
    obj: &[f32],
    bbox: &[f32],
    _kps: &[f32],
    cols: usize,
    stride: usize,
    thr: f32,
    out: &mut Vec<Cand>,
) {
    let st = stride as f32;
    for i in 0..cls.len().min(obj.len()) {
        let score = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
        if !(score >= thr) || bbox.len() < 4 * (i + 1) {
            continue;
        }
        let (r, c) = ((i / cols) as f32, (i % cols) as f32);
        let b = &bbox[4 * i..4 * i + 4];
        let (cx, cy) = ((c + b[0]) * st, (r + b[1]) * st);
        let (w, h) = (b[2].exp() * st, b[3].exp() * st);
        out.push(Cand { x: cx - w / 2.0, y: cy - h / 2.0, w, h, score });
    }
}

/// Greedy non-maximum suppression, best score first.
pub fn nms(mut c: Vec<Cand>, iou_thr: f32) -> Vec<Cand> {
    c.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut keep: Vec<Cand> = Vec::new();
    for b in c {
        let overlaps = keep.iter().any(|k| {
            let ix = ((b.x + b.w).min(k.x + k.w) - b.x.max(k.x)).max(0.0);
            let iy = ((b.y + b.h).min(k.y + k.h) - b.y.max(k.y)).max(0.0);
            let inter = ix * iy;
            let union = b.w * b.h + k.w * k.h - inter;
            union > 0.0 && inter / union > iou_thr
        });
        if !overlaps {
            keep.push(b);
        }
    }
    keep
}

// ---------------------------------------------------------------- BlazeFace (MediaPipe short range)

/// The 896 SSD anchors of the 128 px model: strides 8, 16, 16, 16, fixed size (only the cell centres matter).
pub fn blaze_anchors() -> Vec<[f32; 2]> {
    let strides = [8usize, 16, 16, 16];
    let n = strides.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let mut last = i;
        let mut per_cell = 0;
        while last < n && strides[last] == strides[i] {
            per_cell += 2; // the layer scale and the interpolated scale
            last += 1;
        }
        let fm = 128usize.div_ceil(strides[i]);
        for y in 0..fm {
            for x in 0..fm {
                for _ in 0..per_cell {
                    out.push([(x as f32 + 0.5) / fm as f32, (y as f32 + 0.5) / fm as f32]);
                }
            }
        }
        i = last;
    }
    out
}

#[derive(Clone, Debug)]
pub struct BlazeFace {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
    pub score: f32,
    /// keypoints 0 and 1: the eyes, normalised
    pub eyes: [[f64; 2]; 2],
}

/// The best detection of the BlazeFace outputs (regressors [896,16], logits [896]): the highest score, with its box and
/// keypoints averaged (weighted by score) over the detections that overlap it, like MediaPipe's weighted NMS.
pub fn blaze_best(reg: &[f32], cls: &[f32], anchors: &[[f32; 2]], min_score: f32) -> Option<BlazeFace> {
    if reg.len() < anchors.len() * 16 || cls.len() < anchors.len() {
        return None;
    }
    let mut idx: Vec<usize> = (0..anchors.len()).filter(|&i| sigmoid(cls[i]) >= min_score).collect();
    idx.sort_by(|&a, &b| cls[b].total_cmp(&cls[a]));
    let top = *idx.first()?;
    let decode = |i: usize| -> ([f64; 4], [[f64; 2]; 2]) {
        let r = &reg[16 * i..16 * i + 16];
        let a = anchors[i];
        let s = 128.0f32;
        let (cx, cy) = ((r[0] / s + a[0]) as f64, (r[1] / s + a[1]) as f64);
        let (w, h) = ((r[2] / s) as f64, (r[3] / s) as f64);
        let kp = |j: usize| [(r[4 + 2 * j] / s + a[0]) as f64, (r[5 + 2 * j] / s + a[1]) as f64];
        ([cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0], [kp(0), kp(1)])
    };
    let (b0, _) = decode(top);
    let area = |b: &[f64; 4]| (b[2] - b[0]) * (b[3] - b[1]);
    let (mut sum_b, mut sum_k, mut ws) = ([0f64; 4], [[0f64; 2]; 2], 0f64);
    for &i in &idx {
        let (b, k) = decode(i);
        let ix = (b[2].min(b0[2]) - b[0].max(b0[0])).max(0.0);
        let iy = (b[3].min(b0[3]) - b[1].max(b0[1])).max(0.0);
        let inter = ix * iy;
        let union = area(&b) + area(&b0) - inter;
        if union > 0.0 && inter / union > 0.3 {
            let w = sigmoid(cls[i]) as f64;
            for j in 0..4 {
                sum_b[j] += b[j] * w;
            }
            for j in 0..2 {
                sum_k[j][0] += k[j][0] * w;
                sum_k[j][1] += k[j][1] * w;
            }
            ws += w;
        }
    }
    if ws <= 0.0 || !ws.is_finite() {
        return None; // a degenerate top detection (zero-size box)
    }
    let b: Vec<f64> = sum_b.iter().map(|v| v / ws).collect();
    let eyes = [[sum_k[0][0] / ws, sum_k[0][1] / ws], [sum_k[1][0] / ws, sum_k[1][1] / ws]];
    Some(BlazeFace {
        cx: (b[0] + b[2]) / 2.0,
        cy: (b[1] + b[3]) / 2.0,
        w: b[2] - b[0],
        h: b[3] - b[1],
        score: sigmoid(cls[top]),
        eyes,
    })
}

/// A rotated square window on the source image.
#[derive(Clone, Copy, Debug)]
pub struct Roi {
    pub cx: f64,
    pub cy: f64,
    pub size: f64,
    pub rot: f64,
}

impl Roi {
    /// A point of the 256 px window (pixels) in the source image (pixels).
    pub fn window_to_source(&self, u: f64, v: f64) -> (f64, f64) {
        let f = self.size / 256.0;
        let (c, s) = (self.rot.cos(), self.rot.sin());
        let (du, dv) = (u - 128.0, v - 128.0);
        (self.cx + c * f * du - s * f * dv, self.cy + s * f * du + c * f * dv)
    }
}

/// The window of the landmark stage from a face detection (w, h = source size in pixels).
pub fn face_roi(f: &BlazeFace, w: f64, h: f64) -> Roi {
    let mut rot = -(-(f.eyes[1][1] * h - f.eyes[0][1] * h)).atan2(f.eyes[1][0] * w - f.eyes[0][0] * w);
    rot -= 2.0 * std::f64::consts::PI * ((rot + std::f64::consts::PI) / (2.0 * std::f64::consts::PI)).floor();
    let (bw, bh) = (f.w * w, f.h * h);
    let sx = -roi_shift_y() * bh * rot.sin();
    let sy = roi_shift_y() * bh * rot.cos();
    Roi { cx: f.cx * w + sx, cy: f.cy * h + sy, size: bw.max(bh) * roi_scale(), rot }
}

/// Samples the 256 x 256 window of `roi` from an RGB image, bilinear, black outside; floats 0..1, HWC.
pub fn warp_window(src: &[u8], sw: usize, sh: usize, roi: &Roi) -> Vec<f32> {
    let mut out = vec![0f32; 256 * 256 * 3];
    for v in 0..256usize {
        for u in 0..256usize {
            let (x, y) = roi.window_to_source(u as f64, v as f64);
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
            let at = |xi: f64, yi: f64, c: usize| -> f32 {
                if xi < 0.0 || yi < 0.0 || xi >= sw as f64 || yi >= sh as f64 {
                    0.0
                } else {
                    src[(yi as usize * sw + xi as usize) * 3 + c] as f32
                }
            };
            for c in 0..3 {
                let top = at(x0, y0, c) * (1.0 - fx) + at(x0 + 1.0, y0, c) * fx;
                let bot = at(x0, y0 + 1.0, c) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0, c) * fx;
                out[(v * 256 + u) * 3 + c] = (top * (1.0 - fy) + bot * fy) / 255.0;
            }
        }
    }
    out
}

/// `restcull --engine-compare --db <db> --cache <cache> [--worker-dir <dir>] [--procs N]`: runs the Rust engine on the
/// previews the Python worker already analysed (rows in `faces`) and reports how the results agree and how fast it is.
pub fn compare(db: &Path, cache: &Path, models: &Path, threads: usize) -> Result<(), String> {
    use rusqlite::{Connection, OpenFlags};
    use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let ids: Vec<i64> = {
        let mut q = c
            .prepare("SELECT id FROM photos WHERE status='ok' AND thumb_ok=1 AND analysis_ver>=1 AND id IN (SELECT photo_id FROM faces) ORDER BY id")
            .map_err(|e| e.to_string())?;
        let rows = q.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
    };
    type Row = (f64, f64, f64, f64, Option<f64>, Option<f64>);
    let mut py: Vec<Vec<Row>> = Vec::new();
    for id in &ids {
        let mut q = c
            .prepare("SELECT x,y,w,h,blink_l,blink_r FROM faces WHERE photo_id=?1 ORDER BY idx")
            .map_err(|e| e.to_string())?;
        let rows = q
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .map_err(|e| e.to_string())?;
        py.push(rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?);
    }
    println!("{} photos analysed by Python, {} faces", ids.len(), py.iter().map(|f| f.len()).sum::<usize>());
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Analysis>>> = Mutex::new((0..ids.len()).map(|_| None).collect());
    let t0 = std::time::Instant::now();
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let mut e = match Engine::new(models) {
                    Ok(e) => e,
                    Err(m) => {
                        eprintln!("engine: {m}");
                        return;
                    }
                };
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= ids.len() {
                        break;
                    }
                    match e.analyze(&crate::thumbs::preview_path(cache, ids[i])) {
                        Ok(a) => results.lock().unwrap()[i] = Some(a),
                        Err(m) => eprintln!("photo {}: {m}", ids[i]),
                    }
                }
            });
        }
    });
    let secs = t0.elapsed().as_secs_f64();
    let results = results.into_inner().unwrap();
    let th = crate::exposure::Thresholds::default();
    let (mut faces_py, mut faces_rs, mut matched, mut same_flag, mut blink_err, mut lm_both) = (0, 0, 0, 0, 0.0, 0);
    let mut flag_cm = [[0usize; 4]; 4];
    for (rows, res) in py.iter().zip(&results) {
        let Some(a) = res else { continue };
        faces_py += rows.len();
        faces_rs += a.faces.len();
        for r in rows {
            // the Rust face with the best box overlap
            let best = a.faces.iter().filter_map(|f| {
                let b = f.box_.as_ref()?;
                let iou = {
                    let ix = ((r.0 + r.2).min(b[0] + b[2]) - r.0.max(b[0])).max(0.0);
                    let iy = ((r.1 + r.3).min(b[1] + b[3]) - r.1.max(b[1])).max(0.0);
                    let inter = ix * iy;
                    inter / (r.2 * r.3 + b[2] * b[3] - inter)
                };
                (iou > 0.5).then_some((iou, f))
            }).max_by(|x, y| x.0.total_cmp(&y.0));
            let Some((_, f)) = best else { continue };
            matched += 1;
            let mean = |l: Option<f64>, r: Option<f64>| match (l, r) { (Some(a), Some(b)) => Some((a + b) / 2.0), _ => None };
            let pb = mean(r.4, r.5);
            let rb = f.blink.as_ref().and_then(|v| mean(v.first().copied(), v.get(1).copied()));
            let (fp, fr) = (crate::rank::eyes_flag_t(pb, None, &th), crate::rank::eyes_flag_t(rb, None, &th));
            flag_cm[fp as usize][fr as usize] += 1;
            same_flag += (fp == fr) as usize;
            if let (Some(x), Some(y)) = (pb, rb) {
                blink_err += (x - y).abs();
                lm_both += 1;
            }
        }
    }
    println!("rust: {} photos in {:.1} s = {:.1} photos/s on {} threads", ids.len(), secs, ids.len() as f64 / secs, threads);
    let tot: u64 = STAGE_US.iter().map(|a| a.load(Ordering::Relaxed)).sum::<u64>().max(1);
    for (i, n) in STAGES.iter().enumerate() {
        let us = STAGE_US[i].load(Ordering::Relaxed);
        println!("  {:<16} {:>8.1} s  {:>4.1} %", n, us as f64 / 1e6, 100.0 * us as f64 / tot as f64);
    }
    println!("faces: python {faces_py}, rust {faces_rs}, matched by box {matched}");
    println!(
        "eye flag (0 open, 1 maybe, 2 closed, 3 unknown) agrees on {same_flag}/{matched} = {:.1} %",
        100.0 * same_flag as f64 / matched.max(1) as f64
    );
    println!("mean |blink difference| over {lm_both} faces: {:.4}", blink_err / lm_both.max(1) as f64);
    println!("confusion (rows python, columns rust): {flag_cm:?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blaze_has_896_anchors_inside_the_unit_square() {
        let a = blaze_anchors();
        assert_eq!(a.len(), 896);
        assert!(a.iter().all(|p| (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1])));
        assert_eq!(a[0], [0.5 / 16.0, 0.5 / 16.0]);
    }

    #[test]
    fn bilinear_resize_keeps_flat_colours_and_a_ramp_is_monotonic() {
        let flat = resize_bilinear(&vec![77u8; 16 * 16 * 3], 16, 16, 4, 4);
        assert!(flat.iter().all(|&v| v == 77));
        let ramp: Vec<u8> = (0..16 * 16).flat_map(|i| { let v = ((i % 16) * 16) as u8; [v, v, v] }).collect();
        let r = resize_bilinear(&ramp, 16, 16, 4, 4);
        assert!(r[0] < r[3] && r[3] < r[6] && r[6] < r[9]);
    }

    #[test]
    fn weighted_nms_averages_overlapping_detections() {
        let a = blaze_anchors();
        let (mut reg, mut cls) = (vec![0f32; 896 * 16], vec![-10f32; 896]);
        // two neighbouring anchors fire; their boxes are 0.2 wide (25.6 / 128)
        for (i, score) in [(300usize, 4.0f32), (301, 3.0)] {
            reg[16 * i + 2] = 25.6;
            reg[16 * i + 3] = 25.6;
            cls[i] = score;
        }
        let f = blaze_best(&reg, &cls, &a, 0.3).unwrap();
        let (c0, c1) = (a[300][0] as f64, a[301][0] as f64);
        assert!(f.cx > c0.min(c1) && f.cx < c0.max(c1) || (c0 - c1).abs() < 1e-9);
        assert!(blaze_best(&reg, &vec![-10f32; 896], &a, 0.3).is_none());
    }

    #[test]
    fn laplacian_var_is_zero_for_flat_and_positive_for_texture() {
        assert_eq!(laplacian_var(&vec![90u8; 64 * 64], 64, 64), 0.0);
        let g: Vec<u8> = (0..64 * 64).map(|i| if (i / 64 + i % 64) % 2 == 0 { 0 } else { 255 }).collect();
        assert!(laplacian_var(&g, 64, 64) > 1000.0);
    }

    #[test]
    fn gray_matches_opencv_fixed_point() {
        assert_eq!(gray_of(&[255, 255, 255]), vec![255]);
        assert_eq!(gray_of(&[0, 0, 0]), vec![0]);
        assert_eq!(gray_of(&[255, 0, 0]), vec![76]); // 0.299 * 255
    }

    #[test]
    fn yunet_decode_and_nms_keep_one_of_two_overlapping_boxes() {
        // one scale, 4 columns: cells 5 and 6 both fire with similar boxes
        let n = 16;
        let (mut cls, mut obj, mut bb) = (vec![0f32; n], vec![0f32; n], vec![0f32; 4 * n]);
        for i in [5usize, 6] {
            cls[i] = 0.9;
            obj[i] = 0.9;
            bb[4 * i + 2] = (2.0f32).ln(); // w = 2 cells
            bb[4 * i + 3] = (2.0f32).ln();
        }
        let mut c = Vec::new();
        yunet_decode(&cls, &obj, &bb, &[], 4, 8, 0.7, &mut c);
        assert_eq!(c.len(), 2);
        assert!((c[0].w - 16.0).abs() < 1e-4);
        assert_eq!(nms(c, 0.3).len(), 1);
    }

    #[test]
    fn upright_face_roi_has_no_rotation_and_its_window_maps_the_centre_to_the_centre() {
        let f = BlazeFace { cx: 0.5, cy: 0.5, w: 0.4, h: 0.4, score: 0.9, eyes: [[0.4, 0.45], [0.6, 0.45]] };
        let roi = face_roi(&f, 384.0, 384.0);
        assert!(roi.rot.abs() < 1e-9);
        let (x, y) = roi.window_to_source(128.0, 128.0);
        assert!((x - roi.cx).abs() < 1e-9 && (y - roi.cy).abs() < 1e-9);
        // a flat grey image stays grey inside the image and black outside
        let img = vec![200u8; 384 * 384 * 3];
        let w = warp_window(&img, 384, 384, &roi);
        assert!((w[(128 * 256 + 128) * 3] - 200.0 / 255.0).abs() < 1e-5);
    }
}
