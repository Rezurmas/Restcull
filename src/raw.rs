//! RAW support without decoding the RAW: every camera stores a ready JPEG preview in the file, and Restcull
//! needs only that (thumbnail, 2048 px preview, face analysis). The method is brand-independent:
//! we look in the file for all valid JPEG streams (SOI → segments → EOI), discard lossless ones
//! (that is RAW data, SOF3 etc.) and take the largest. Orientation and date are read from the TIFF container (ARW, NEF,
//! CR2, DNG, ORF, RW2, PEF, SRW…), from CMT1/CMT2 boxes (CR3) or from the EXIF of the preview itself (RAF, X3F…).
//! The original is only read.
use std::path::Path;

/// Extensions treated as RAW (lowercase).
pub const RAW_EXTS: &[&str] = &[
    "3fr", "ari", "arq", "arw", "bay", "cr2", "cr3", "crw", "dcr", "dcs", "dng", "erf", "fff",
    "gpr", "iiq", "k25", "kdc", "mdc", "mef", "mos", "mrw", "nef", "nrw", "orf", "ori", "pef",
    "raf", "raw", "rw2", "rwl", "sr2", "srf", "srw", "x3f",
];

fn ext_of(p: &Path) -> Option<String> {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

pub fn is_raw(p: &Path) -> bool {
    ext_of(p)
        .map(|e| RAW_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

pub fn is_jpeg(p: &Path) -> bool {
    matches!(ext_of(p).as_deref(), Some("jpg") | Some("jpeg"))
}

/// Is the file a photo Restcull handles (JPG or RAW).
pub fn is_photo(p: &Path) -> bool {
    is_jpeg(p) || is_raw(p)
}

#[derive(Debug, Clone)]
pub struct Preview {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// orientation from the RAW container (1..8); when absent, the preview EXIF decides
    pub orientation: Option<u32>,
    pub exif_ts: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
struct Cand {
    start: usize,
    end: usize,
    w: u32,
    h: u32,
}

fn be16(b: &[u8], i: usize) -> Option<usize> {
    Some(((*b.get(i)? as usize) << 8) | *b.get(i + 1)? as usize)
}

/// Walks the JPEG structure from `s` (points at FF D8). Returns the end (after EOI) and dimensions, only for
/// lossy modes (baseline/extended/progressive). Anything else (lossless JPEG with RAW data, garbage) gives None.
fn walk_jpeg(b: &[u8], s: usize) -> Option<Cand> {
    let mut i = s + 2;
    let (mut w, mut h, mut sof) = (0u32, 0u32, false);
    loop {
        if *b.get(i)? != 0xFF {
            return None;
        }
        while *b.get(i + 1)? == 0xFF {
            i += 1; // fill bytes
        }
        let m = *b.get(i + 1)?;
        match m {
            0xD9 => {
                return if sof && w > 0 && h > 0 {
                    Some(Cand {
                        start: s,
                        end: i + 2,
                        w,
                        h,
                    })
                } else {
                    None
                };
            }
            0x01 | 0xD0..=0xD7 => {
                i += 2;
                continue;
            }
            0xD8 | 0x00 => return None,
            _ => {}
        }
        let len = be16(b, i + 2)?;
        if len < 2 {
            return None;
        }
        match m {
            0xC0..=0xC2 => {
                h = be16(b, i + 5)? as u32;
                w = be16(b, i + 7)? as u32;
                sof = true;
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None, // lossless/arithmetic: not our preview
            _ => {}
        }
        i += 2 + len;
        if m == 0xDA {
            // entropy-coded data up to the next marker other than RSTn and the 00 stuffing byte
            loop {
                let p = memchr::memchr(0xFF, b.get(i..)?)? + i;
                match *b.get(p + 1)? {
                    0x00 | 0xD0..=0xD7 => i = p + 2,
                    0xFF => i = p + 1,
                    _ => {
                        i = p;
                        break;
                    }
                }
            }
        }
    }
}

/// All valid lossy JPEG streams in the file, without nested ones (an EXIF thumbnail inside a preview).
fn find_jpegs(b: &[u8]) -> Vec<Cand> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = b.get(i..).and_then(|t| memchr::memchr(0xFF, t)) {
        let s = i + p;
        if b.get(s + 1) == Some(&0xD8) && b.get(s + 2) == Some(&0xFF) {
            if let Some(c) = walk_jpeg(b, s) {
                i = c.end;
                out.push(c);
                continue;
            }
        }
        i = s + 1;
    }
    out
}

struct Tiff<'a> {
    b: &'a [u8],
    base: usize,
    le: bool,
}

impl<'a> Tiff<'a> {
    fn new(b: &'a [u8], base: usize) -> Option<Self> {
        let h = b.get(base..base + 4)?;
        let le = match &h[..2] {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Tiff { b, base, le })
    }
    fn u16(&self, o: usize) -> Option<u32> {
        let v = self.b.get(o..o + 2)?;
        Some(if self.le {
            u16::from_le_bytes([v[0], v[1]])
        } else {
            u16::from_be_bytes([v[0], v[1]])
        } as u32)
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let v = self.b.get(o..o + 4)?;
        let a = [v[0], v[1], v[2], v[3]];
        Some(if self.le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        })
    }
    fn ascii(&self, entry: usize) -> Option<&'a [u8]> {
        let n = self.u32(entry + 4)? as usize;
        if n == 0 || n > 64 {
            return None;
        }
        if n <= 4 {
            return self.b.get(entry + 8..entry + 8 + n);
        }
        let off = self.base + self.u32(entry + 8)? as usize;
        self.b.get(off..off + n)
    }
    /// Searches one IFD: orientation (0x112), dates (0x9003, 0x132) and the pointer to the Exif IFD (0x8769).
    fn ifd(&self, off: usize, meta: &mut TiffMeta, exif_ptr: &mut Option<usize>) -> Option<()> {
        let n = self.u16(off)? as usize;
        if n == 0 || n > 512 {
            return None;
        }
        for k in 0..n {
            let e = off + 2 + 12 * k;
            match self.u16(e)? {
                0x0112 => {
                    if let Some(v) = self.u16(e + 8).filter(|v| (1..=8).contains(v)) {
                        meta.orientation.get_or_insert(v);
                    }
                }
                0x8769 => *exif_ptr = Some(self.base + self.u32(e + 8)? as usize),
                0x9003 => {
                    if let Some(t) = self.ascii(e).and_then(crate::thumbs::parse_exif_dt) {
                        meta.ts = Some(t);
                    }
                }
                0x0132 => {
                    if let Some(t) = self.ascii(e).and_then(crate::thumbs::parse_exif_dt) {
                        meta.ts_fallback.get_or_insert(t);
                    }
                }
                _ => {}
            }
        }
        Some(())
    }
    fn read(&self, meta: &mut TiffMeta) {
        let Some(ifd0) = self.u32(self.base + 4).map(|o| self.base + o as usize) else {
            return;
        };
        let mut exif = None;
        if self.ifd(ifd0, meta, &mut exif).is_some() {
            if let Some(x) = exif {
                let _ = self.ifd(x, meta, &mut None);
            }
        }
    }
}

#[derive(Default, Debug)]
struct TiffMeta {
    orientation: Option<u32>,
    ts: Option<i64>,
    ts_fallback: Option<i64>,
}

fn container_meta(b: &[u8]) -> TiffMeta {
    let mut m = TiffMeta::default();
    if let Some(t) = Tiff::new(b, 0) {
        t.read(&mut m);
    } else if b.len() > 12 && &b[4..8] == b"ftyp" {
        // CR3 (ISO BMFF): CMT1 = IFD0 (orientation), CMT2 = Exif IFD (date)
        let head = &b[..b.len().min(1 << 20)];
        for tag in [b"CMT1", b"CMT2"] {
            if let Some(p) = head.windows(4).position(|w| w == tag) {
                if let Some(t) = Tiff::new(b, p + 4) {
                    t.read(&mut m);
                }
            }
        }
    }
    m
}

/// Orientation and date from the RAW container (without the preview), needed also when the image is decoded by the fallback.
pub fn container(b: &[u8]) -> (Option<u32>, Option<i64>) {
    let m = container_meta(b);
    (m.orientation, m.ts.or(m.ts_fallback))
}

/// Extracts the largest JPEG preview from a RAW file (whole file bytes). Err when the file has no usable preview.
pub fn extract(b: &[u8]) -> Result<Preview, String> {
    let mut cands = find_jpegs(b);
    cands.sort_by_key(|c| std::cmp::Reverse(c.w as u64 * c.h as u64));
    let mut dec = turbojpeg::Decompressor::new().map_err(|e| e.to_string())?;
    for c in cands {
        let data = &b[c.start..c.end];
        // whether the decoder has a chance to open it (header)
        if dec.read_header(data).is_err() {
            continue;
        }
        let meta = container_meta(b);
        return Ok(Preview {
            jpeg: data.to_vec(),
            width: c.w,
            height: c.h,
            orientation: meta.orientation,
            exif_ts: meta.ts.or(meta.ts_fallback),
        });
    }
    Err("the RAW file has no embedded JPEG preview".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use turbojpeg::{Image, PixelFormat, Subsamp};

    fn jpeg(w: usize, h: usize, v: u8) -> Vec<u8> {
        let px = vec![v; w * h * 3];
        let img = Image {
            pixels: &px[..],
            width: w,
            pitch: 3 * w,
            height: h,
            format: PixelFormat::RGB,
        };
        turbojpeg::compress(img, 80, Subsamp::Sub2x2)
            .unwrap()
            .to_vec()
    }

    #[test]
    fn extensions() {
        assert!(
            is_raw(Path::new("a/B.ARW"))
                && is_raw(Path::new("x.cr3"))
                && is_raw(Path::new("x.DNG"))
        );
        assert!(
            !is_raw(Path::new("x.jpg"))
                && !is_raw(Path::new("x.png"))
                && !is_raw(Path::new("x.xmp"))
        );
        assert!(
            is_photo(Path::new("x.JPEG"))
                && is_photo(Path::new("x.orf"))
                && !is_photo(Path::new("x.txt"))
        );
    }

    #[test]
    fn picks_largest_jpeg_among_noise() {
        let small = jpeg(40, 30, 10);
        let big = jpeg(320, 200, 200);
        let mut f = vec![0xFFu8; 7]; // FF FF FF... must not confuse the search
        f.extend_from_slice(b"II*\0xxxxxxxx");
        f.extend_from_slice(&small);
        f.extend_from_slice(&[0x12; 100]);
        f.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xC3, 0x00, 0x05, 1, 2, 3]); // lossless: rejected
        f.extend_from_slice(&big);
        let p = extract(&f).unwrap();
        assert_eq!((p.width, p.height), (320, 200));
        assert_eq!(p.jpeg, big);
    }

    #[test]
    fn nested_thumbnail_is_not_a_candidate() {
        // a preview containing another complete JPEG inside (an EXIF thumbnail) counts as one stream
        let inner = jpeg(16, 16, 50);
        let outer = jpeg(64, 64, 90);
        let mut f = outer[..2].to_vec();
        // APP1 with a thumbnail inside
        let mut app = vec![0xFF, 0xE1];
        let len = (2 + inner.len()) as u16;
        app.extend_from_slice(&len.to_be_bytes());
        app.extend_from_slice(&inner);
        f.extend_from_slice(&app);
        f.extend_from_slice(&outer[2..]);
        let c = find_jpegs(&f);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].w, c[0].h), (64, 64));
    }

    #[test]
    fn no_preview_is_an_error() {
        assert!(extract(&[0u8; 1000]).is_err());
        let mut f = vec![0u8; 100];
        f.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0]); // truncated stream
        assert!(extract(&f).is_err());
    }

    fn tiff_le(orientation: u16, date: &str) -> Vec<u8> {
        // IFD0: orientation + Exif pointer; Exif IFD: DateTimeOriginal
        let mut t = b"II*\0".to_vec();
        t.extend_from_slice(&8u32.to_le_bytes());
        t.extend_from_slice(&2u16.to_le_bytes());
        // 0x112 SHORT 1 = orientation
        t.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0]);
        t.extend_from_slice(&[orientation as u8, (orientation >> 8) as u8, 0, 0]);
        // 0x8769 LONG 1 -> offset 38
        t.extend_from_slice(&[0x69, 0x87, 4, 0, 1, 0, 0, 0]);
        t.extend_from_slice(&38u32.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes()); // next IFD
        assert_eq!(t.len(), 38);
        t.extend_from_slice(&1u16.to_le_bytes());
        t.extend_from_slice(&[0x03, 0x90, 2, 0, 20, 0, 0, 0]);
        t.extend_from_slice(&(38u32 + 2 + 12 + 4).to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        t.extend_from_slice(date.as_bytes());
        t.push(0);
        t
    }

    #[test]
    fn reads_orientation_and_date_from_tiff_container() {
        let mut f = tiff_le(6, "2024:03:05 10:20:30");
        f.extend_from_slice(&jpeg(80, 60, 120));
        let p = extract(&f).unwrap();
        assert_eq!(p.orientation, Some(6));
        assert_eq!(p.exif_ts, Some(1709634030));
        assert_eq!((p.width, p.height), (80, 60));
    }

    #[test]
    fn non_tiff_container_gives_no_container_meta() {
        let mut f = b"FUJIFILMCCD-RAW 0201".to_vec();
        f.extend_from_slice(&jpeg(80, 60, 120));
        let p = extract(&f).unwrap();
        assert_eq!((p.orientation, p.exif_ts), (None, None));
    }

    /// Manual check on real samples: `RESTCULL_RAW_DIR=<folder> cargo test raw_samples -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn raw_samples() {
        let Some(dir) = std::env::var_os("RESTCULL_RAW_DIR") else {
            return;
        };
        let out = std::env::var_os("RESTCULL_RAW_OUT");
        let mut n = 0;
        let mut bad = 0;
        for e in walkdir::WalkDir::new(dir).into_iter().flatten() {
            if !e.file_type().is_file() || !is_raw(e.path()) {
                continue;
            }
            let t = std::time::Instant::now();
            let b = std::fs::read(e.path()).unwrap();
            let r = extract(&b);
            n += 1;
            match r {
                Ok(p) => {
                    println!(
                        "OK  {:>4}x{:<4} {:>6}KB o={:?} ts={} {:>4}ms {}",
                        p.width,
                        p.height,
                        p.jpeg.len() / 1024,
                        p.orientation,
                        p.exif_ts.is_some(),
                        t.elapsed().as_millis(),
                        e.path().display()
                    );
                    if let Some(o) = &out {
                        let name = e.path().file_name().unwrap().to_string_lossy().into_owned();
                        let _ = std::fs::write(Path::new(o).join(format!("{name}.jpg")), &p.jpeg);
                    }
                }
                Err(m) => {
                    bad += 1;
                    println!("ERR {m} {}", e.path().display());
                }
            }
        }
        println!("TOTAL {n}, without preview {bad}");
    }
}
