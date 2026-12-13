//! Exposure and softness metrics of a frame (B4) and the sensitivity levels that turn all measurements into flags (B5).
//!
//! The metrics are counted from the 480 px thumbnail already in the cache, so nothing is decoded from the original and
//! the step can be repeated for a folder scanned by an older version. Only the *flags* depend on the sensitivity:
//! changing the level recomputes them from the stored numbers (and the stored face measurements), never from pixels.
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// What was measured on one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// median brightness in EV against middle grey (0.18 linear); 0 = a typical well exposed scene
    pub ev: f64,
    /// share of pixels with all three channels at 250 or more (a blown-out pixel; one saturated channel, like a red shirt, is not)
    pub clip_hi: f64,
    /// share of pixels with luma at 5 or less
    pub clip_lo: f64,
    /// gradient energy (always compared with the other frames of a series, never shown)
    pub edge: f64,
    /// 1 = edges equally strong in both directions, towards 0 = one direction is smeared (motion)
    pub aniso: f64,
}

fn srgb_to_linear(v: u8) -> f64 {
    let c = v as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Measures an RGB buffer (any size; the thumbnail is about 480 px).
pub fn measure(rgb: &[u8], w: usize, h: usize) -> Option<Metrics> {
    if w < 8 || h < 8 || rgb.len() < 3 * w * h {
        return None;
    }
    let mut hist = [0u32; 256];
    let mut luma = vec![0u8; w * h];
    let (mut hi, mut lo) = (0usize, 0usize);
    for (i, px) in rgb[..3 * w * h].chunks_exact(3).enumerate() {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let y = (0.2126 * r + 0.7152 * g + 0.0722 * b).round().clamp(0.0, 255.0) as u8;
        luma[i] = y;
        hist[y as usize] += 1;
        if px[0] >= 250 && px[1] >= 250 && px[2] >= 250 {
            hi += 1;
        }
        if y <= 5 {
            lo += 1;
        }
    }
    let n = w * h;
    // median of the luma code, then to EV
    let (mut acc, mut med) = (0usize, 0u8);
    for (v, c) in hist.iter().enumerate() {
        acc += *c as usize;
        if acc * 2 >= n {
            med = v as u8;
            break;
        }
    }
    let ev = (srgb_to_linear(med).max(1.0 / 4096.0) / 0.18).log2().clamp(-8.0, 6.0);
    // gradient energy in x and y over the interior (central differences)
    let (mut ex, mut ey) = (0.0f64, 0.0f64);
    for y in 1..h - 1 {
        let row = y * w;
        for x in 1..w - 1 {
            let gx = luma[row + x + 1] as f64 - luma[row + x - 1] as f64;
            let gy = luma[row + w + x] as f64 - luma[row - w + x] as f64;
            ex += gx * gx;
            ey += gy * gy;
        }
    }
    let cnt = ((w - 2) * (h - 2)) as f64;
    let (ex, ey) = (ex / cnt, ey / cnt);
    let aniso = if ex.max(ey) <= 0.0 { 1.0 } else { ex.min(ey) / ex.max(ey) };
    Some(Metrics {
        ev,
        clip_hi: hi as f64 / n as f64,
        clip_lo: lo as f64 / n as f64,
        edge: (ex + ey).sqrt(),
        aniso,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Gentle,
    Balanced,
    Strict,
}

impl Level {
    pub fn parse(s: &str) -> Option<Level> {
        match s {
            "gentle" => Some(Level::Gentle),
            "balanced" => Some(Level::Balanced),
            "strict" => Some(Level::Strict),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Level::Gentle => "gentle",
            Level::Balanced => "balanced",
            Level::Strict => "strict",
        }
    }
}

/// Every threshold that turns a measurement into a flag. `Balanced` is the behaviour the program had before the levels existed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// eyes: blink score from which the eyes count as closed / possibly closed
    pub blink_closed: f64,
    pub blink_maybe: f64,
    /// face blur flag: sharpness relative to the same face in the neighbouring frames, below this value
    pub blur_rel: f64,
    /// soft frame: edge energy relative to the sharpest frame of the series, below this value
    pub soft_rel: f64,
    /// overexposure: share of clipped pixels from which the frame is flagged
    pub clip_hi: f64,
    /// median brightness (EV) from which a frame with some clipping counts as over-exposed
    pub ev_over: f64,
    /// median brightness (EV, as a positive number of stops below grey) from which a frame without highlights is under-exposed.
    /// Indoor event photos are often 1.5 EV below grey at the median, so the balanced level starts at 3 stops.
    pub ev_under: f64,
    /// face blur model (worker/blur.py): blur probability (1 - p_sharp) from which a face counts as blurry on its own.
    /// Calibrated on a reviewed set (culling-train/calib_blur.py): at 0.97 no confirmed-sharp face is flagged and
    /// 20 of 21 confirmed-blurry photos are; the model's raw scores are poorly calibrated below about 0.95.
    pub blur_model: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds::for_level(Level::Balanced)
    }
}

impl Thresholds {
    pub fn for_level(l: Level) -> Thresholds {
        match l {
            Level::Gentle => Thresholds { blink_closed: 0.60, blink_maybe: 0.45, blur_rel: 0.25, soft_rel: 0.40, clip_hi: 0.10, ev_over: 2.5, ev_under: 3.5, blur_model: 0.98 },
            Level::Balanced => Thresholds { blink_closed: 0.50, blink_maybe: 0.35, blur_rel: 0.35, soft_rel: 0.55, clip_hi: 0.05, ev_over: 2.0, ev_under: 3.0, blur_model: 0.97 },
            Level::Strict => Thresholds { blink_closed: 0.42, blink_maybe: 0.28, blur_rel: 0.45, soft_rel: 0.70, clip_hi: 0.02, ev_over: 1.5, ev_under: 2.5, blur_model: 0.95 },
        }
    }
}

pub fn load_level(c: &Connection) -> Level {
    c.query_row("SELECT value FROM settings WHERE key='sensitivity'", [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|s| Level::parse(&s))
        .unwrap_or(Level::Balanced)
}

pub fn save_level(c: &Connection, l: Level) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO settings(key, value) VALUES('sensitivity', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![l.name()],
    )
    .map(|_| ())
}

/// 0 fine, 1 over-exposed, 2 under-exposed.
pub fn exposure_flag(m: &Metrics, t: &Thresholds) -> i64 {
    // clipped highlights on their own, or a bright frame with at least a little clipping (a snow scene is bright but not clipped)
    if m.clip_hi >= t.clip_hi || (m.ev >= t.ev_over && m.clip_hi >= t.clip_hi / 4.0) {
        return 1;
    }
    // dark and without any highlight: a night scene has lamps, an under-exposed frame has none
    if m.ev <= -t.ev_under && m.clip_hi < 0.002 {
        return 2;
    }
    0
}

/// A frame much softer than the sharpest frame of its series (`best` = the highest edge energy in the series).
pub fn soft_flag(edge: f64, best: f64, t: &Thresholds) -> bool {
    best > 0.0 && edge / best < t.soft_rel
}

/// Measures every frame of a folder that has a thumbnail and no metrics yet. The database lock is held only to read and to write.
pub fn run_metrics(db: &Arc<Mutex<Connection>>, cache: &Path, dir_id: i64) -> Result<usize, String> {
    let pending: Vec<i64> = {
        let c = db.lock().unwrap();
        let mut q = c
            .prepare("SELECT id FROM photos WHERE dir_id=?1 AND status='ok' AND thumb_ok=1 AND ev IS NULL ORDER BY id")
            .map_err(|e| e.to_string())?;
        let rows = q.query_map(params![dir_id], |r| r.get(0)).map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
    };
    let mut done = 0;
    for chunk in pending.chunks(200) {
        let mut out: Vec<(i64, Metrics)> = Vec::with_capacity(chunk.len());
        for id in chunk {
            if let Some(m) = measure_file(&crate::thumbs::thumb_path(cache, *id)) {
                out.push((*id, m));
            }
        }
        let mut c = db.lock().unwrap();
        let tx = c.transaction().map_err(|e| e.to_string())?;
        for (id, m) in &out {
            tx.execute(
                "UPDATE photos SET ev=?2, clip_hi=?3, clip_lo=?4, edge=?5, aniso=?6 WHERE id=?1",
                params![id, m.ev, m.clip_hi, m.clip_lo, m.edge, m.aniso],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        done += out.len();
    }
    Ok(done)
}

fn measure_file(path: &Path) -> Option<Metrics> {
    let data = std::fs::read(path).ok()?;
    let mut d = turbojpeg::Decompressor::new().ok()?;
    let h = d.read_header(&data).ok()?;
    let mut img = turbojpeg::Image {
        pixels: vec![0u8; 3 * h.width * h.height],
        width: h.width,
        pitch: 3 * h.width,
        height: h.height,
        format: turbojpeg::PixelFormat::RGB,
    };
    d.decompress(&data, img.as_deref_mut()).ok()?;
    measure(&img.pixels, h.width, h.height)
}

/// Recomputes `flag_exp` and `flag_soft` of a folder from the stored metrics. A softness flag needs the other frames of the
/// series for comparison, so a photo outside a series never gets one.
pub fn flag_dir(tx: &rusqlite::Transaction, dir_id: i64, t: &Thresholds) -> rusqlite::Result<()> {
    // a frame without measurements (changed file, failed decode) must not keep flags from older numbers
    tx.execute("UPDATE photos SET flag_exp=0, flag_soft=0 WHERE dir_id=?1 AND ev IS NULL AND (flag_exp<>0 OR flag_soft<>0)", params![dir_id])?;
    struct R {
        id: i64,
        series: Option<i64>,
        m: Metrics,
    }
    let rows: Vec<R> = {
        let mut q = tx.prepare(
            "SELECT id, series_id, ev, clip_hi, clip_lo, edge, aniso FROM photos
             WHERE dir_id=?1 AND status='ok' AND ev IS NOT NULL",
        )?;
        let it = q.query_map(params![dir_id], |r| {
            Ok(R {
                id: r.get(0)?,
                series: r.get(1)?,
                m: Metrics { ev: r.get(2)?, clip_hi: r.get(3)?, clip_lo: r.get(4)?, edge: r.get(5)?, aniso: r.get(6)? },
            })
        })?;
        it.collect::<rusqlite::Result<_>>()?
    };
    let mut best: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
    for r in &rows {
        if let Some(s) = r.series {
            let e = best.entry(s).or_insert(0.0);
            if r.m.edge > *e {
                *e = r.m.edge;
            }
        }
    }
    for r in &rows {
        let soft = r.series.and_then(|s| best.get(&s)).map_or(false, |b| soft_flag(r.m.edge, *b, t));
        tx.execute(
            "UPDATE photos SET flag_exp=?2, flag_soft=?3 WHERE id=?1",
            params![r.id, exposure_flag(&r.m, t), soft as i64],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(v: u8, w: usize, h: usize) -> Vec<u8> {
        vec![v; 3 * w * h]
    }

    /// vertical stripes: strong horizontal gradient, none vertical
    fn stripes(w: usize, h: usize, period: usize) -> Vec<u8> {
        let mut b = Vec::with_capacity(3 * w * h);
        for _ in 0..h {
            for x in 0..w {
                let v = if (x / period) % 2 == 0 { 40 } else { 200 };
                b.extend_from_slice(&[v, v, v]);
            }
        }
        b
    }

    #[test]
    fn grey_card_is_about_zero_ev() {
        // sRGB 118 is middle grey (18 % linear)
        let m = measure(&flat(118, 32, 32), 32, 32).unwrap();
        assert!(m.ev.abs() < 0.15, "{}", m.ev);
        assert_eq!(m.clip_hi, 0.0);
    }

    #[test]
    fn white_and_black_frames_clip() {
        let w = measure(&flat(255, 32, 32), 32, 32).unwrap();
        assert!(w.clip_hi > 0.99 && w.ev > 2.0);
        let b = measure(&flat(0, 32, 32), 32, 32).unwrap();
        assert!(b.clip_lo > 0.99 && b.ev < -3.0);
        assert!(exposure_flag(&w, &Thresholds::default()) == 1);
        assert!(exposure_flag(&b, &Thresholds::default()) == 2);
    }

    #[test]
    fn stripes_are_directional_and_blur_lowers_edge_energy() {
        let sharp = measure(&stripes(64, 64, 2), 64, 64).unwrap();
        assert!(sharp.aniso < 0.05, "stripes have gradients only in x: {}", sharp.aniso);
        let wide = measure(&stripes(64, 64, 16), 64, 64).unwrap();
        // the same contrast with wide stripes has far fewer edges
        assert!(wide.edge < sharp.edge);
        let f = measure(&flat(120, 64, 64), 64, 64).unwrap();
        assert_eq!(f.edge, 0.0);
        assert_eq!(f.aniso, 1.0);
    }

    #[test]
    fn too_small_input_is_none() {
        assert!(measure(&flat(0, 4, 4), 4, 4).is_none());
        assert!(measure(&[0u8; 10], 32, 32).is_none());
    }

    #[test]
    fn one_saturated_channel_is_not_a_blown_out_pixel() {
        let red: Vec<u8> = (0..32 * 32).flat_map(|_| [255u8, 40, 40]).collect();
        assert_eq!(measure(&red, 32, 32).unwrap().clip_hi, 0.0);
        let white_wall: Vec<u8> = (0..32 * 32).flat_map(|i| if i % 2 == 0 { [252u8, 253, 251] } else { [120, 120, 120] }).collect();
        assert!((measure(&white_wall, 32, 32).unwrap().clip_hi - 0.5).abs() < 1e-9);
    }

    #[test]
    fn levels_are_ordered_from_gentle_to_strict() {
        let (g, b, s) = (Thresholds::for_level(Level::Gentle), Thresholds::default(), Thresholds::for_level(Level::Strict));
        assert!(g.blink_closed > b.blink_closed && b.blink_closed > s.blink_closed);
        assert!(g.blink_maybe > b.blink_maybe && b.blink_maybe > s.blink_maybe);
        assert!(g.blur_rel < b.blur_rel && b.blur_rel < s.blur_rel);
        assert!(g.soft_rel < b.soft_rel && b.soft_rel < s.soft_rel);
        assert!(g.clip_hi > b.clip_hi && b.clip_hi > s.clip_hi);
        assert!(g.ev_over > b.ev_over && b.ev_over > s.ev_over);
        assert!(g.ev_under > b.ev_under && b.ev_under > s.ev_under);
        // the balanced level keeps the values from before the levels existed
        assert_eq!((b.blink_closed, b.blink_maybe, b.blur_rel), (0.50, 0.35, 0.35));
        assert_eq!(Level::parse("strict"), Some(Level::Strict));
        assert_eq!(Level::parse("nonsense"), None);
    }

    #[test]
    fn a_bright_scene_without_clipping_is_not_over_exposed_and_a_night_scene_with_lamps_is_not_under() {
        let t = Thresholds::default();
        let snow = Metrics { ev: 2.2, clip_hi: 0.0, clip_lo: 0.0, edge: 10.0, aniso: 0.9 };
        assert_eq!(exposure_flag(&snow, &t), 0);
        let night = Metrics { ev: -3.5, clip_hi: 0.01, clip_lo: 0.5, edge: 10.0, aniso: 0.9 };
        assert_eq!(exposure_flag(&night, &t), 0);
        let dark = Metrics { ev: -3.5, clip_hi: 0.0, clip_lo: 0.5, edge: 10.0, aniso: 0.9 };
        assert_eq!(exposure_flag(&dark, &t), 2);
        // stricter level catches the borderline frame
        let borderline = Metrics { ev: 1.7, clip_hi: 0.03, clip_lo: 0.0, edge: 10.0, aniso: 0.9 };
        assert_eq!(exposure_flag(&borderline, &t), 0);
        assert_eq!(exposure_flag(&borderline, &Thresholds::for_level(Level::Strict)), 1);
    }

    #[test]
    fn soft_frame_is_relative_to_the_sharpest_of_the_series() {
        let t = Thresholds::default();
        assert!(soft_flag(4.0, 10.0, &t));
        assert!(!soft_flag(6.0, 10.0, &t));
        assert!(!soft_flag(0.0, 0.0, &t));
    }

    #[test]
    fn flag_dir_marks_the_soft_frame_of_a_series_and_levels_change_the_result() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE photos(id INTEGER PRIMARY KEY, dir_id INT, status TEXT, series_id INT, ev REAL, clip_hi REAL,
               clip_lo REAL, edge REAL, aniso REAL, flag_exp INT NOT NULL DEFAULT 0, flag_soft INT NOT NULL DEFAULT 0);
             INSERT INTO photos(id,dir_id,status,series_id,ev,clip_hi,clip_lo,edge,aniso) VALUES
               (1,1,'ok',7, 0.0,0.0,0.0,10.0,0.9),
               (2,1,'ok',7, 0.0,0.0,0.0, 6.0,0.2),
               (3,1,'ok',7, 0.0,0.0,0.0, 3.0,0.2),
               (4,1,'ok',NULL, 0.0,0.0,0.0, 1.0,0.2),
               (5,1,'ok',NULL, 2.4,0.03,0.0, 5.0,0.9),
               (6,1,'ok',NULL, NULL,NULL,NULL,NULL,NULL);
             UPDATE photos SET flag_exp=1, flag_soft=1 WHERE id=6;",
        )
        .unwrap();
        let flags = |c: &Connection| -> Vec<(i64, i64, i64)> {
            let mut q = c.prepare("SELECT id, flag_exp, flag_soft FROM photos ORDER BY id").unwrap();
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect()
        };
        let tx = c.transaction().unwrap();
        flag_dir(&tx, 1, &Thresholds::default()).unwrap();
        tx.commit().unwrap();
        // balanced: frame 3 is below 55 % of the sharpest frame; frame 2 (60 %) is not; a single photo is never soft;
        // frame 5 is bright (+2.4 EV, above 2.0) with some clipping (3 %, above a quarter of the 5 % limit) => over-exposed;
        // frame 6 was never measured: its stale flags are cleared
        assert_eq!(flags(&c), vec![(1, 0, 0), (2, 0, 0), (3, 0, 1), (4, 0, 0), (5, 1, 0), (6, 0, 0)]);
        let tx = c.transaction().unwrap();
        flag_dir(&tx, 1, &Thresholds::for_level(Level::Strict)).unwrap();
        tx.commit().unwrap();
        // strict: the 70 % limit catches frame 2 as well
        assert_eq!(flags(&c), vec![(1, 0, 0), (2, 0, 1), (3, 0, 1), (4, 0, 0), (5, 1, 0), (6, 0, 0)]);
        let tx = c.transaction().unwrap();
        flag_dir(&tx, 1, &Thresholds::for_level(Level::Gentle)).unwrap();
        tx.commit().unwrap();
        // gentle: +2.4 EV is below 2.5 and 3 % clipping is below 10 %, so frame 5 is fine again
        assert_eq!(flags(&c), vec![(1, 0, 0), (2, 0, 0), (3, 0, 1), (4, 0, 0), (5, 0, 0), (6, 0, 0)]);
    }

    /// deterministic texture (an LCG), brightness 60..200
    fn texture(w: usize, h: usize) -> Vec<u8> {
        let mut x: u32 = 12345;
        (0..w * h)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                60 + ((x >> 24) % 141) as u8
            })
            .collect()
    }

    /// box blur of a grey texture, `kx` pixels wide and `ky` pixels tall, returned as RGB
    fn blurred(grey: &[u8], w: usize, h: usize, kx: usize, ky: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(3 * w * h);
        for y in 0..h {
            for x in 0..w {
                let (mut sum, mut n) = (0u32, 0u32);
                for dy in 0..ky {
                    for dx in 0..kx {
                        let yy = (y + dy).saturating_sub(ky / 2).min(h - 1);
                        let xx = (x + dx).saturating_sub(kx / 2).min(w - 1);
                        sum += grey[yy * w + xx] as u32;
                        n += 1;
                    }
                }
                let v = (sum / n) as u8;
                out.extend_from_slice(&[v, v, v]);
            }
        }
        out
    }

    #[test]
    fn motion_blur_and_defocus_lower_edge_energy_but_only_motion_is_directional() {
        let (w, h) = (96, 96);
        let g = texture(w, h);
        let sharp = measure(&blurred(&g, w, h, 1, 1), w, h).unwrap();
        let motion = measure(&blurred(&g, w, h, 9, 1), w, h).unwrap(); // smeared along x only
        let defocus = measure(&blurred(&g, w, h, 5, 5), w, h).unwrap();
        let t = Thresholds::default();
        assert!(soft_flag(motion.edge, sharp.edge, &t), "motion {} vs sharp {}", motion.edge, sharp.edge);
        assert!(soft_flag(defocus.edge, sharp.edge, &t), "defocus {} vs sharp {}", defocus.edge, sharp.edge);
        // a texture has isotropic edges; a horizontal smear removes the x gradients only
        assert!(sharp.aniso > 0.8, "{}", sharp.aniso);
        assert!(motion.aniso < 0.5, "{}", motion.aniso);
        assert!(defocus.aniso > 0.7, "{}", defocus.aniso);
        // a faintly softer frame is not flagged
        let slight = measure(&blurred(&g, w, h, 2, 2), w, h).unwrap();
        assert!(!soft_flag(slight.edge, sharp.edge, &Thresholds::for_level(Level::Gentle)));
    }

    #[test]
    fn sensitivity_roundtrips_in_settings() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);").unwrap();
        assert_eq!(load_level(&c), Level::Balanced);
        save_level(&c, Level::Strict).unwrap();
        assert_eq!(load_level(&c), Level::Strict);
        save_level(&c, Level::Gentle).unwrap();
        assert_eq!(load_level(&c), Level::Gentle);
    }
}
