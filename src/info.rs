//! Full-size image (zoom 100 %) and EXIF details (inspector) of one photo, read on demand from the original.
//! Nothing is cached or written: the original file is only read.
use serde_json::{json, Map, Value};
use std::{io::Cursor, path::Path};
use turbojpeg::{Decompressor, Image, PixelFormat, Subsamp};

/// Largest image (pixels) that is rotated; the lossless transform loads every DCT coefficient, the slow path a 3-byte RGB buffer.
const MAX_ROTATE_PIXELS: usize = 150_000_000;

/// The image at its full resolution as JPEG bytes, upright. A JPEG without a rotation tag is returned
/// byte for byte (no recompression). A RAW file gives its embedded preview; a RAW whose preview is only a
/// thumbnail has no full-size image (the LibRaw decode is a temporary file, deleted after indexing).
/// Rotation drops the ICC profile (turbojpeg has no option to keep it), so a rotated AdobeRGB photo
/// looks slightly different at 100 %.
pub fn full_jpeg(path: &str) -> Result<Vec<u8>, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let (jpeg, orientation) = if crate::raw::is_raw(Path::new(path)) {
        let pv = crate::raw::extract(&data)?;
        // a thumbnail is not the photo: better an error (the UI keeps the preview) than a 160 px picture
        if pv.width.max(pv.height) < crate::thumbs::MIN_PREVIEW_LONG {
            return Err("this RAW file has no full-size preview".into());
        }
        let o = pv.orientation.unwrap_or_else(|| read_orientation(&pv.jpeg));
        (pv.jpeg, o)
    } else {
        let o = read_orientation(&data);
        (data, o)
    };
    if !(2..=8).contains(&orientation) {
        return Ok(jpeg); // upright, or a garbage tag value: serve the bytes untouched
    }
    // the same size cap for the lossless and the decoding path (the transform loads all DCT coefficients)
    let (w, h) = {
        let mut d = Decompressor::new().map_err(|e| e.to_string())?;
        let hd = d.read_header(&jpeg).map_err(|e| e.to_string())?;
        (hd.width, hd.height)
    };
    if w * h > MAX_ROTATE_PIXELS {
        return Err("the image is too large to rotate".into());
    }
    // lossless and fast: the DCT blocks are rotated, nothing is decoded; refused when the edges are not
    // whole MCU blocks (then the slow path below decodes and encodes again)
    if let Some(op) = transform_op(orientation) {
        let mut t = turbojpeg::Transform::op(op);
        t.perfect = true;
        t.copy_none = true; // drops the old orientation tag (and the ICC profile, like the preview does)
        if let Ok(out) = turbojpeg::transform(&t, &jpeg) {
            return Ok(out.to_vec());
        }
    }
    let mut d = Decompressor::new().map_err(|e| e.to_string())?;
    let h = d.read_header(&jpeg).map_err(|e| e.to_string())?;
    let mut img = Image {
        pixels: vec![0u8; 3 * h.width * h.height],
        width: h.width,
        pitch: 3 * h.width,
        height: h.height,
        format: PixelFormat::RGB,
    };
    d.decompress(&jpeg, img.as_deref_mut())
        .map_err(|e| e.to_string())?;
    let (px, w, hh) = crate::thumbs::orient(img.pixels, h.width, h.height, orientation);
    let out = Image {
        pixels: &px[..],
        width: w,
        pitch: 3 * w,
        height: hh,
        format: PixelFormat::RGB,
    };
    turbojpeg::compress(out, 93, Subsamp::Sub2x2)
        .map(|b| b.to_vec())
        .map_err(|e| e.to_string())
}

/// EXIF orientation (2..8) as the equivalent lossless JPEG transform.
fn transform_op(orientation: u32) -> Option<turbojpeg::TransformOp> {
    use turbojpeg::TransformOp as T;
    Some(match orientation {
        2 => T::Hflip,
        3 => T::Rot180,
        4 => T::Vflip,
        5 => T::Transpose,
        6 => T::Rot90,
        7 => T::Transverse,
        8 => T::Rot270,
        _ => return None,
    })
}

fn read_orientation(jpeg: &[u8]) -> u32 {
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(jpeg))
        .ok()
        .and_then(|ex| {
            ex.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        })
        .unwrap_or(1)
}

/// The EXIF tags the inspector shows, as ready-to-read text. Missing tags are left out.
pub fn exif_info(path: &str) -> Result<Value, String> {
    let mut data = std::fs::read(path).map_err(|e| e.to_string())?;
    fix_tiff_magic(&mut data);
    // a RAW container is read directly; when that fails (CR3, RAF), the embedded JPEG is tried
    let read = |b: &[u8]| exif::Reader::new().read_from_container(&mut Cursor::new(b));
    let ex = match read(&data) {
        Ok(e) => e,
        Err(first) => match crate::raw::extract(&data) {
            Ok(pv) => read(&pv.jpeg).map_err(|e| e.to_string())?,
            Err(_) => return Err(first.to_string()),
        },
    };
    let text = |tag: exif::Tag| -> Option<String> {
        let f = ex.get_field(tag, exif::In::PRIMARY)?;
        // text tags may hold several strings, most of them empty: join the real ones
        let s = match &f.value {
            exif::Value::Ascii(v) => v
                .iter()
                .map(|x| String::from_utf8_lossy(x).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            _ => f.display_value().with_unit(&ex).to_string().trim().to_string(),
        };
        (!s.is_empty() && s != "0" && s != "unknown").then_some(s)
    };
    let mut m = Map::new();
    let mut put = |key: &str, v: Option<String>| {
        if let Some(v) = v {
            m.insert(key.into(), Value::String(v));
        }
    };
    let make = text(exif::Tag::Make);
    let model = text(exif::Tag::Model);
    // the model often repeats the make ("OLYMPUS OM-1" / "OLYMPUS CORPORATION")
    let camera = match (&make, &model) {
        (Some(a), Some(b)) if b.to_lowercase().contains(&a.split_whitespace().next().unwrap_or("").to_lowercase()) => Some(b.clone()),
        (Some(a), Some(b)) => Some(format!("{} {}", a.split_whitespace().next().unwrap_or(a), b)),
        (None, Some(b)) => Some(b.clone()),
        (Some(a), None) => Some(a.clone()),
        _ => None,
    };
    put("camera", camera);
    put("lens", text(exif::Tag::LensModel));
    put("exposure", text(exif::Tag::ExposureTime));
    put("aperture", text(exif::Tag::FNumber));
    put("iso", text(exif::Tag::PhotographicSensitivity));
    put("focal", text(exif::Tag::FocalLength));
    put("focal35", text(exif::Tag::FocalLengthIn35mmFilm));
    put("bias", text(exif::Tag::ExposureBiasValue));
    put("program", text(exif::Tag::ExposureProgram));
    put("metering", text(exif::Tag::MeteringMode));
    // "not fired, no return light detection function, forced" -> "not fired"
    put("flash", text(exif::Tag::Flash).map(|f| f.split(',').next().unwrap_or(&f).trim().to_string()));
    put("white_balance", text(exif::Tag::WhiteBalance));
    put("date", text(exif::Tag::DateTimeOriginal).map(|d| date_text(&d)));
    Ok(json!(m))
}

/// Olympus (ORF: "IIRO", "IIRS") and Panasonic (RW2: "IIU\0") write a TIFF with a private magic number
/// instead of 42, which the EXIF reader refuses. The copy in memory gets the standard one; the file stays.
fn fix_tiff_magic(b: &mut [u8]) {
    if b.len() > 8 && &b[..2] == b"II" && matches!(&b[2..4], b"RO" | b"RS" | b"U\0") {
        b[2] = 0x2A;
        b[3] = 0x00;
    }
}

/// "2026:11:06 12:40:38" ->"2026-11-06 12:40:38" (EXIF writes colons in the date part).
fn date_text(d: &str) -> String {
    match d.as_bytes() {
        [_, _, _, _, b':', _, _, b':', _, _, ..] => {
            let mut s = d.to_string();
            s.replace_range(4..5, "-");
            s.replace_range(7..8, "-");
            s
        }
        _ => d.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exif_date_gets_dashes() {
        assert_eq!(date_text("2026:11:06 12:40:38"), "2026-11-06 12:40:38");
        assert_eq!(date_text("2026-11-06 12:40:38"), "2026-11-06 12:40:38");
        assert_eq!(date_text("x"), "x");
    }

    use super::*;

    fn jpeg(w: usize, h: usize) -> Vec<u8> {
        let px = vec![128u8; w * h * 3];
        let img = Image {
            pixels: &px[..],
            width: w,
            pitch: 3 * w,
            height: h,
            format: PixelFormat::RGB,
        };
        turbojpeg::compress(img, 80, Subsamp::Sub2x2).unwrap().to_vec()
    }

    #[test]
    fn upright_jpeg_is_returned_unchanged() {
        let dir = std::env::temp_dir().join(format!("restcull_info_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.jpg");
        let j = jpeg(64, 48);
        std::fs::write(&p, &j).unwrap();
        assert_eq!(full_jpeg(p.to_str().unwrap()).unwrap(), j);
        // no EXIF block: an empty (but valid) answer, not a crash
        assert!(exif_info(p.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rotation_is_lossless_and_swaps_the_sides() {
        // 64 x 48 is a whole number of 16 px MCUs: a perfect transform
        let j = jpeg(64, 48);
        let mut t = turbojpeg::Transform::op(transform_op(6).unwrap());
        t.perfect = true;
        t.copy_none = true;
        let out = turbojpeg::transform(&t, &j).unwrap();
        let h = Decompressor::new().unwrap().read_header(&out).unwrap();
        assert_eq!((h.width, h.height), (48, 64));
        assert!(transform_op(1).is_none() && transform_op(9).is_none());
    }

    #[test]
    fn private_tiff_magic_is_normalised() {
        for m in [*b"RO", *b"RS", *b"U\0"] {
            let mut b = vec![b'I', b'I', m[0], m[1], 8, 0, 0, 0, 0, 0];
            fix_tiff_magic(&mut b);
            assert_eq!(&b[..4], &[b'I', b'I', 0x2A, 0]);
        }
        let mut other = b"MM\0*\0\0\0\x08\0\0".to_vec();
        let copy = other.clone();
        fix_tiff_magic(&mut other);
        assert_eq!(other, copy);
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(full_jpeg("Z:/no/such/file.jpg").is_err());
        assert!(exif_info("Z:/no/such/file.jpg").is_err());
    }
}
