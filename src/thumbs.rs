//! Phase 2: one pass per file. JPG decoded at 1/2 scale -> 2048 px preview + 480 px thumbnail
//! (respecting EXIF orientation) + 256-bit dHash + dimensions + EXIF date. Originals are read-only.
use crate::scan::Progress;
use fast_image_resize::{
    images::Image as FrImage, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
};
use rayon::prelude::*;
use rusqlite::{params, Connection};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use turbojpeg::{Decompressor, Image, PixelFormat, ScalingFactor, Subsamp};

pub const THUMB_LONG: usize = 480;
pub const PREVIEW_LONG: usize = 2048;
const BATCH: usize = 64;
const THREADS: usize = 8;

#[derive(Debug)]
pub struct Meta {
    pub width: i64,
    pub height: i64,
    pub exif_ts: Option<i64>,
    pub dhash: Vec<u8>,
}

#[derive(Debug)]
#[allow(dead_code)] // the error text is only visible in Debug
pub enum Fail {
    Missing,
    Error(String),
    /// A RAW without a usable embedded preview (missing or too small): the fallback decoder is needed
    NeedDecode,
}

/// Where the image of a RAW file comes from.
#[derive(Clone, Copy, PartialEq)]
pub enum Src {
    /// embedded preview; too small or missing => `NeedDecode`
    Auto,
    /// image decoded by LibRaw (`cache/rawdec/<id>.jpg`), already rotated
    Decoded,
    /// fallback decoder unavailable: take even a small embedded preview
    AcceptSmall,
}

/// A preview shorter than this is too small for face analysis: we prefer to decode the RAW.
pub const MIN_PREVIEW_LONG: u32 = 1000;

pub fn decoded_path(cache: &Path, id: i64) -> PathBuf {
    cache.join("rawdec").join(format!("{id}.jpg"))
}

pub fn thumb_path(cache: &Path, id: i64) -> PathBuf {
    cache.join("thumb").join(format!("{id}.jpg"))
}
pub fn preview_path(cache: &Path, id: i64) -> PathBuf {
    cache.join("preview").join(format!("{id}.jpg"))
}

/// Rotates/flips an RGB buffer according to EXIF orientation (1..8). Returns (buffer, width, height).
pub fn orient(buf: Vec<u8>, w: usize, h: usize, o: u32) -> (Vec<u8>, usize, usize) {
    if !(2..=8).contains(&o) {
        return (buf, w, h);
    }
    let (nw, nh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; buf.len()];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x), // 8
            };
            let s = (sy * w + sx) * 3;
            let d = (y * nw + x) * 3;
            out[d..d + 3].copy_from_slice(&buf[s..s + 3]);
        }
    }
    (out, nw, nh)
}

/// 256-bit dHash: grayscale averaged to a 17x16 grid, bit = brightness(x+1) > brightness(x). 32 bytes.
pub fn dhash256(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (cols, rows) = (17usize, 16usize);
    let mut grid = vec![0f32; cols * rows];
    for cy in 0..rows {
        let (y0, y1) = (cy * h / rows, ((cy + 1) * h / rows).max(cy * h / rows + 1));
        for cx in 0..cols {
            let (x0, x1) = (cx * w / cols, ((cx + 1) * w / cols).max(cx * w / cols + 1));
            let mut sum = 0f32;
            let mut n = 0f32;
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let i = (y * w + x) * 3;
                    sum += 0.299 * rgb[i] as f32
                        + 0.587 * rgb[i + 1] as f32
                        + 0.114 * rgb[i + 2] as f32;
                    n += 1.0;
                }
            }
            grid[cy * cols + cx] = if n > 0.0 { sum / n } else { 0.0 };
        }
    }
    let mut out = vec![0u8; 32];
    let mut bit = 0;
    for cy in 0..rows {
        for cx in 0..cols - 1 {
            if grid[cy * cols + cx + 1] > grid[cy * cols + cx] {
                out[bit / 8] |= 0x80 >> (bit % 8);
            }
            bit += 1;
        }
    }
    out
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// "YYYY:MM:DD HH:MM:SS" -> unix seconds. A zeroed date (0000:00:00) gives None.
pub fn parse_exif_dt(s: &[u8]) -> Option<i64> {
    let t = std::str::from_utf8(s)
        .ok()?
        .trim_matches(char::from(0))
        .trim();
    let b: Vec<&str> = t.split([':', ' ']).collect();
    if b.len() < 6 {
        return None;
    }
    let n: Vec<i64> = b[..6]
        .iter()
        .map(|x| x.parse().ok())
        .collect::<Option<_>>()?;
    if n[0] < 1900 || !(1..=12).contains(&n[1]) || !(1..=31).contains(&n[2]) {
        return None;
    }
    Some(days_from_civil(n[0], n[1], n[2]) * 86400 + n[3] * 3600 + n[4] * 60 + n[5])
}

fn read_exif(data: &[u8]) -> (u32, Option<i64>) {
    let mut c = Cursor::new(data);
    match exif::Reader::new().read_from_container(&mut c) {
        Ok(ex) => {
            let o = ex
                .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
                .unwrap_or(1);
            let ts = ex
                .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
                .and_then(|f| match &f.value {
                    exif::Value::Ascii(v) => v.first().and_then(|s| parse_exif_dt(s)),
                    _ => None,
                });
            (o, ts)
        }
        Err(_) => (1, None),
    }
}

fn resize_rgb(
    resizer: &mut Resizer,
    src: Vec<u8>,
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
) -> Result<Vec<u8>, String> {
    let src_img = FrImage::from_vec_u8(sw as u32, sh as u32, src, PixelType::U8x3)
        .map_err(|e| e.to_string())?;
    let mut dst = FrImage::new(dw as u32, dh as u32, PixelType::U8x3);
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    resizer
        .resize(&src_img, &mut dst, &opts)
        .map_err(|e| e.to_string())?;
    Ok(dst.into_vec())
}

fn fit(w: usize, h: usize, long: usize) -> (usize, usize) {
    let m = w.max(h);
    if m <= long {
        return (w, h);
    }
    (
        ((w * long) as f64 / m as f64).round().max(1.0) as usize,
        ((h * long) as f64 / m as f64).round().max(1.0) as usize,
    )
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("jpg.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn encode(rgb: &[u8], w: usize, h: usize, quality: i32) -> Result<Vec<u8>, String> {
    let img = Image {
        pixels: rgb,
        width: w,
        pitch: 3 * w,
        height: h,
        format: PixelFormat::RGB,
    };
    turbojpeg::compress(img, quality, Subsamp::Sub2x2)
        .map(|b| b.to_vec())
        .map_err(|e| e.to_string())
}

pub fn process_one(path: &str, id: i64, cache: &Path, src: Src) -> Result<Meta, Fail> {
    let data = std::fs::read(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Fail::Missing
        } else {
            Fail::Error(e.to_string())
        }
    })?;
    let err = |e: &dyn ToString| Fail::Error(e.to_string());
    // RAW: we work on the embedded JPEG preview (or on the image from the fallback decoder);
    // orientation and date from the container take precedence over the preview EXIF
    let (data, from_raw, upright) = if crate::raw::is_raw(Path::new(path)) {
        match src {
            Src::Decoded => {
                let (o, t) = crate::raw::container(&data);
                let img = std::fs::read(decoded_path(cache, id)).map_err(|e| err(&e))?;
                (img, Some((o, t)), true)
            }
            _ => match crate::raw::extract(&data) {
                Ok(pv)
                    if src == Src::AcceptSmall || pv.width.max(pv.height) >= MIN_PREVIEW_LONG =>
                {
                    (pv.jpeg, Some((pv.orientation, pv.exif_ts)), false)
                }
                _ if src == Src::Auto => return Err(Fail::NeedDecode),
                Ok(_) => return Err(Fail::Error("preview too small".into())),
                Err(e) => return Err(Fail::Error(e)),
            },
        }
    } else {
        (data, None, false)
    };
    let (mut orientation, mut exif_ts) = read_exif(&data);
    if let Some((o, t)) = from_raw {
        orientation = o.unwrap_or(orientation);
        exif_ts = t.or(exif_ts);
    }
    if upright {
        orientation = 1; // LibRaw already rotated the image
    }

    let mut d = Decompressor::new().map_err(|e| err(&e))?;
    let scaling = ScalingFactor::ONE_HALF;
    d.set_scaling_factor(scaling).map_err(|e| err(&e))?;
    let full = d.read_header(&data).map_err(|e| err(&e))?;
    let sh = full.scaled(scaling);
    let mut img = Image {
        pixels: vec![0u8; 3 * sh.width * sh.height],
        width: sh.width,
        pitch: 3 * sh.width,
        height: sh.height,
        format: PixelFormat::RGB,
    };
    d.decompress(&data, img.as_deref_mut())
        .map_err(|e| err(&e))?;
    drop(data);

    let mut resizer = Resizer::new();
    let (pw, ph) = fit(sh.width, sh.height, PREVIEW_LONG);
    let preview = if (pw, ph) == (sh.width, sh.height) {
        img.pixels
    } else {
        resize_rgb(&mut resizer, img.pixels, sh.width, sh.height, pw, ph).map_err(Fail::Error)?
    };
    let (preview, pw, ph) = orient(preview, pw, ph, orientation);

    let (tw, th) = fit(pw, ph, THUMB_LONG);
    let thumb = resize_rgb(&mut resizer, preview.clone(), pw, ph, tw, th).map_err(Fail::Error)?;
    let dhash = dhash256(&thumb, tw, th);

    let pj = encode(&preview, pw, ph, 85).map_err(Fail::Error)?;
    let tj = encode(&thumb, tw, th, 80).map_err(Fail::Error)?;
    write_atomic(&preview_path(cache, id), &pj).map_err(|e| err(&e))?;
    write_atomic(&thumb_path(cache, id), &tj).map_err(|e| err(&e))?;

    let (fw, fh) = if (5..=8).contains(&orientation) {
        (full.height, full.width)
    } else {
        (full.width, full.height)
    };
    Ok(Meta {
        width: fw as i64,
        height: fh as i64,
        exif_ts,
        dhash,
    })
}

pub fn run_thumbs(
    db: &Arc<Mutex<Connection>>,
    cache: &Path,
    rawdec: Option<&crate::worker::Config>,
    dir_id: i64,
    base: &Progress,
    emit: &dyn Fn(&Progress),
) -> Result<Progress, String> {
    let pending: Vec<(i64, String)> = {
        let c = db.lock().unwrap();
        let mut q = c
            .prepare("SELECT id, path FROM photos WHERE dir_id=?1 AND status='ok' AND thumb_ok=0 ORDER BY id")
            .map_err(|e| e.to_string())?;
        let rows = q
            .query_map(params![dir_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string())?
    };
    let mut p = Progress {
        phase: "thumbs".into(),
        done: 0,
        total: pending.len() as u64,
        failed: 0,
        finished: false,
        error: None,
        ..base.clone()
    };
    emit(&p);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(THREADS)
        .build()
        .map_err(|e| e.to_string())?;
    for chunk in pending.chunks(BATCH) {
        let mut results: Vec<(i64, Result<Meta, Fail>)> = pool.install(|| {
            chunk
                .par_iter()
                .map(|(id, path)| (*id, process_one(path, *id, cache, Src::Auto)))
                .collect()
        });
        // RAW without a usable preview: fallback decoder (LibRaw); when there is none, take even a small preview
        let need: Vec<(i64, String)> = chunk
            .iter()
            .zip(results.iter())
            .filter(|(_, (_, r))| matches!(r, Err(Fail::NeedDecode)))
            .map(|(c, _)| c.clone())
            .collect();
        if !need.is_empty() {
            let ok = rawdec
                .map(|cfg| crate::worker::decode_raws(cfg, cache, &need))
                .unwrap_or_default();
            let again: Vec<(i64, Result<Meta, Fail>)> = pool.install(|| {
                need.par_iter()
                    .map(|(id, path)| {
                        let src = if ok.contains(id) {
                            Src::Decoded
                        } else {
                            Src::AcceptSmall
                        };
                        let r = process_one(path, *id, cache, src);
                        let _ = std::fs::remove_file(decoded_path(cache, *id));
                        (*id, r)
                    })
                    .collect()
            });
            for (id, r) in again {
                if let Some(slot) = results.iter_mut().find(|(i, _)| *i == id) {
                    slot.1 = r;
                }
            }
        }
        {
            let mut c = db.lock().unwrap();
            let tx = c.transaction().map_err(|e| e.to_string())?;
            for (id, r) in &results {
                match r {
                    Ok(m) => {
                        tx.execute(
                            "UPDATE photos SET width=?2, height=?3, exif_ts=?4, dhash=?5, thumb_ok=1 WHERE id=?1",
                            params![id, m.width, m.height, m.exif_ts, m.dhash],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    Err(Fail::Missing) => {
                        tx.execute(
                            "UPDATE photos SET status='missing' WHERE id=?1",
                            params![id],
                        )
                        .map_err(|e| e.to_string())?;
                        p.skipped += 1;
                    }
                    Err(Fail::Error(_)) | Err(Fail::NeedDecode) => {
                        tx.execute("UPDATE photos SET thumb_ok=2 WHERE id=?1", params![id])
                            .map_err(|e| e.to_string())?;
                        p.failed += 1;
                    }
                }
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        p.done += chunk.len() as u64;
        emit(&p);
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(v: u8) -> [u8; 3] {
        [v, v, v]
    }

    #[test]
    fn orient_rotates_clockwise() {
        // 2x1 image: [A B]; a 90° clockwise rotation gives 1x2: A on top, B at the bottom
        let buf: Vec<u8> = [px(1), px(2)].concat();
        let (out, w, h) = orient(buf, 2, 1, 6);
        assert_eq!((w, h), (1, 2));
        assert_eq!(out, [px(1), px(2)].concat());
    }

    #[test]
    fn orient_180_and_identity() {
        let buf: Vec<u8> = [px(1), px(2)].concat();
        let (out, w, h) = orient(buf.clone(), 2, 1, 3);
        assert_eq!((w, h, out), (2, 1, [px(2), px(1)].concat()));
        let (same, _, _) = orient(buf.clone(), 2, 1, 1);
        assert_eq!(same, buf);
    }

    #[test]
    fn orient_8_is_counter_clockwise() {
        // [A B] rotated 90° counter-clockwise: B on top, A at the bottom
        let buf: Vec<u8> = [px(1), px(2)].concat();
        let (out, w, h) = orient(buf, 2, 1, 8);
        assert_eq!((w, h), (1, 2));
        assert_eq!(out, [px(2), px(1)].concat());
    }

    #[test]
    fn dhash_flat_image_is_zero_and_gradient_is_all_ones() {
        let flat = vec![128u8; 34 * 32 * 3];
        assert!(dhash256(&flat, 34, 32).iter().all(|b| *b == 0));
        let mut grad = vec![0u8; 34 * 32 * 3];
        for y in 0..32 {
            for x in 0..34 {
                let v = (x * 7) as u8;
                let i = (y * 34 + x) * 3;
                grad[i..i + 3].copy_from_slice(&[v, v, v]);
            }
        }
        assert!(dhash256(&grad, 34, 32).iter().all(|b| *b == 0xFF));
    }

    #[test]
    fn exif_date_parsing() {
        assert_eq!(parse_exif_dt(b"2024:03:05 10:20:30"), Some(1709634030));
        assert_eq!(parse_exif_dt(b"0000:00:00 00:00:00"), None);
        assert_eq!(parse_exif_dt(b"garbage"), None);
    }

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(2592, 1944, 2048), (2048, 1536));
        assert_eq!(fit(1944, 2592, 480), (360, 480));
        assert_eq!(fit(100, 50, 480), (100, 50));
    }
}
