//! Phase 6: eye and sharpness flags and the frame suggestion in a series.
//! Faces are chained between consecutive frames of a series by IoU (no identity recognition).
//! Sharpness is always relative (a face / the sharpest frame of the same face in the series); absolute values
//! are never shown anywhere. Nothing is rated or rejected automatically.
use rusqlite::{params, Connection};
use crate::exposure::Thresholds;
use std::collections::HashMap;

pub const IOU_MIN: f64 = 0.4;
// The blink and blur thresholds are in `exposure::Thresholds` (sensitivity levels); the balanced level has the values below.
/// Blur flag (balanced: 0.35): face sharpness relative to the sharpest face among neighbouring frames (±NEIGHBOR_WIN) in which the same
/// face has a similar position (IoU ≥ NEIGHBOR_IOU, i.e. a similar pose). The threshold was chosen by a blind visual check: the difference is
/// visible only below about 0.3; comparing with the whole track (an older version of the plan) gave 11% correct flags.
pub const NEIGHBOR_WIN: usize = 2;
pub const NEIGHBOR_IOU: f64 = 0.6;
/// The eye flag in a series counts only when that face has clearly open eyes in some frame
/// (tells a blink from permanently squinting eyes / a lowered gaze).
pub const OPEN_REF_MARGIN: f64 = 0.15;
/// Face blur model rules within one frame (the model threshold itself is `Thresholds::blur_model`).
/// A face blurry by the model counts as intended depth of field when another face of the same frame is clearly
/// sharper (`sharp` at least SHARPER_GAP times higher, measured the same way) and the model finds it less blurry
/// (a neighbour without model output, e.g. under 90 px, counts by the sharpness ratio alone: it can only remove a flag).
/// Comparing absolute sharpness across faces is unreliable (texture differs), so this comparison may only remove
/// a flag, never create one. Gap and motion threshold chosen on a reviewed photo set (culling-train/calib_blur.py).
pub const SHARPER_GAP: f64 = 2.5;
/// gradient anisotropy of a face from which its blur is called motion rather than defocus
pub const MOTION_DIR: f64 = 4.0;
pub const NOTE_DOF: i64 = 1; // out of the focal plane (likely on purpose), information only
pub const NOTE_CHECK: i64 = 2; // check: main face blurry while a smaller one is sharp, or directional blur next to a sharp face
pub const NOTE_BLURRY: i64 = 3; // blurry with nothing sharper in the frame: feeds the blur flag

#[derive(Clone, Debug)]
pub struct Face {
    #[allow(dead_code)]
    pub photo_id: i64,
    pub idx: i64,
    pub bbox: [f64; 4],
    pub lm: bool,
    pub blink: Option<f64>,
    pub smile: Option<f64>,
    pub sharp: Option<f64>,
    /// face blur model: probabilities [sharp, defocus, motion] and the directional measure (None without the model)
    pub bp: Option<[f64; 3]>,
    pub bdir: Option<f64>,
}

/// Per-face result of the blur model rules in one frame: (note, type), see NOTE_* and `blur_type` in db.rs.
pub fn model_notes(faces: &[Face], t_model: f64) -> Vec<(i64, i64)> {
    let pb = |f: &Face| f.bp.map(|p| 1.0 - p[0]);
    let main = faces
        .iter()
        .enumerate()
        .max_by(|a, b| (a.1.bbox[2] * a.1.bbox[3]).total_cmp(&(b.1.bbox[2] * b.1.bbox[3])))
        .map(|(i, _)| i);
    faces
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let (Some(b), Some(s)) = (pb(f), f.sharp) else { return (0, 0) };
            if b < t_model {
                return (0, 0);
            }
            let kind = if f.bdir.unwrap_or(0.0) >= MOTION_DIR { 2 } else { 1 };
            let sharper = faces.iter().enumerate().any(|(j, g)| {
                j != i && g.sharp.is_some_and(|gs| gs >= SHARPER_GAP * s) && pb(g).map_or(true, |gb| gb < b)
            });
            let note = if !sharper {
                NOTE_BLURRY
            } else if Some(i) == main || kind == 2 {
                NOTE_CHECK
            } else {
                NOTE_DOF
            };
            (note, kind)
        })
        .collect()
}

pub fn iou(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let (ax1, ay1, ax2, ay2) = (a[0], a[1], a[0] + a[2], a[1] + a[3]);
    let (bx1, by1, bx2, by2) = (b[0], b[1], b[0] + b[2], b[1] + b[3]);
    let iw = (ax2.min(bx2) - ax1.max(bx1)).max(0.0);
    let ih = (ay2.min(by2) - ay1.max(by1)).max(0.0);
    let inter = iw * ih;
    let uni = a[2] * a[3] + b[2] * b[3] - inter;
    if uni <= 0.0 {
        0.0
    } else {
        inter / uni
    }
}

/// Assigns track numbers to faces in consecutive frames. Input: a list of frames, each a list of faces.
/// Returns for each frame a vector of track numbers in the same order.
pub fn assign_tracks(frames: &[Vec<Face>]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::with_capacity(frames.len());
    let mut next = 0usize;
    for (t, fr) in frames.iter().enumerate() {
        let mut ids = vec![usize::MAX; fr.len()];
        if t > 0 {
            let prev = &frames[t - 1];
            let mut cand: Vec<(f64, usize, usize)> = Vec::new();
            for (i, f) in fr.iter().enumerate() {
                for (j, g) in prev.iter().enumerate() {
                    let v = iou(&f.bbox, &g.bbox);
                    if v >= IOU_MIN {
                        cand.push((v, i, j));
                    }
                }
            }
            cand.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut used_prev = vec![false; prev.len()];
            for (_, i, j) in cand {
                if ids[i] == usize::MAX && !used_prev[j] {
                    ids[i] = out[t - 1][j];
                    used_prev[j] = true;
                }
            }
        }
        for id in ids.iter_mut() {
            if *id == usize::MAX {
                *id = next;
                next += 1;
            }
        }
        out.push(ids);
    }
    out
}

/// 0 open, 1 probably closed, 2 closed, 3 unknown (no landmarker result)
#[cfg(test)]
pub fn eyes_flag(blink: Option<f64>, min_in_track: Option<f64>) -> i64 {
    eyes_flag_t(blink, min_in_track, &Thresholds::default())
}

pub fn eyes_flag_t(blink: Option<f64>, min_in_track: Option<f64>, t: &Thresholds) -> i64 {
    let Some(b) = blink else { return 3 };
    let raw = if b >= t.blink_closed {
        2
    } else if b >= t.blink_maybe {
        1
    } else {
        0
    };
    if raw == 0 {
        return 0;
    }
    // a series with the same face: without a frame with clearly open eyes there is no reference point
    // (permanently squinting eyes), so we lower the flag to "probably", but only when we know the reference
    match min_in_track {
        Some(m) if m > b - OPEN_REF_MARGIN && raw == 2 => 1,
        Some(m) if m > b - OPEN_REF_MARGIN && raw == 1 => 0,
        _ => raw,
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct FrameOut {
    pub photo_id: i64,
    pub flag_eyes: i64,
    pub flag_blur: i64,
    /// 1 when the blur flag comes (also) from the blur model, not only from the comparison with neighbouring frames
    pub blur_model: i64,
    /// strongest model note of the frame (NOTE_*) and its type (1 defocus, 2 motion)
    pub blur_note: i64,
    pub blur_type: i64,
    pub face_count: i64,
    pub score: Option<f64>,
    pub feat: Option<crate::learn::Feat>,
    pub faces: Vec<(i64, usize, Option<f64>, i64, i64, (i64, i64))>, // (idx, track, sharp_rel, eyes_flag, blur_flag, (blur_note, blur_type))
}

pub struct FrameIn {
    pub photo_id: i64,
    pub global_sharp: f64,
    pub faces: Vec<Face>,
    /// M5 suggestion score of the whole frame (`worker/compo.py`), None without the composition models.
    pub m5: Option<f64>,
}

/// M5 differences smaller than this inside a series count as none (the frames are effectively the same to it).
pub const M5_MIN_RANGE: f64 = 0.005;

/// M5 scaled to 0..1 within the series (min-max); 0.5 when unknown or when the series has no real spread.
pub fn m5_rel(frames: &[FrameIn]) -> Vec<f64> {
    let vals: Vec<f64> = frames.iter().filter_map(|f| f.m5).collect();
    let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    frames
        .iter()
        .map(|f| match f.m5 {
            Some(v) if hi - lo >= M5_MIN_RANGE => (v - lo) / (hi - lo),
            _ => 0.5,
        })
        .collect()
}

/// Computes flags and the score of every frame in a series. `in_series=false` (a single photo): only absolute eye flags, no score.
#[cfg(test)]
pub fn rank(frames: &[FrameIn], in_series: bool) -> Vec<FrameOut> {
    rank_t(frames, in_series, &crate::learn::DEFAULT_W, &Thresholds::default())
}

/// `thr`: the sensitivity thresholds of the eye and blur flags.
pub fn rank_t(frames: &[FrameIn], in_series: bool, w: &crate::learn::Feat, thr: &Thresholds) -> Vec<FrameOut> {
    let faces: Vec<Vec<Face>> = frames.iter().map(|f| f.faces.clone()).collect();
    let tracks = if in_series {
        assign_tracks(&faces)
    } else {
        faces.iter().map(|f| (0..f.len()).collect()).collect()
    };
    // track statistics
    let mut min_blink: HashMap<usize, f64> = HashMap::new();
    let mut len: HashMap<usize, usize> = HashMap::new();
    for (t, fr) in faces.iter().enumerate() {
        for (i, f) in fr.iter().enumerate() {
            let k = tracks[t][i];
            *len.entry(k).or_insert(0) += 1;
            if let Some(b) = f.blink {
                let e = min_blink.entry(k).or_insert(b);
                if b < *e {
                    *e = b;
                }
            }
        }
    }
    let max_global = frames
        .iter()
        .map(|f| f.global_sharp)
        .fold(0.0_f64, f64::max);
    let m5 = m5_rel(frames);
    let mut out = Vec::new();
    for (t, fr) in frames.iter().enumerate() {
        let mut o = FrameOut {
            photo_id: fr.photo_id,
            face_count: fr.faces.len() as i64,
            ..Default::default()
        };
        let frame_rel = if max_global > 0.0 {
            fr.global_sharp / max_global
        } else {
            1.0
        };
        let (mut pen, mut pen_n) = (0.0, 0);
        let (mut srel_sum, mut srel_n) = (0.0, 0);
        let (mut smile_sum, mut smile_n) = (0.0, 0);
        let notes = model_notes(&fr.faces, thr.blur_model);
        for (i, f) in fr.faces.iter().enumerate() {
            let k = tracks[t][i];
            let tl = len[&k];
            let min_b = if in_series && tl >= 2 {
                min_blink.get(&k).copied()
            } else {
                None
            };
            let ef = eyes_flag_t(f.blink, min_b, thr);
            let srel = if in_series && tl >= 2 {
                local_rel(&faces, &tracks, t, i)
            } else {
                None
            };
            let (note, kind) = notes[i];
            let model_blurry = note == NOTE_BLURRY;
            let bf = srel.map(|r| (r < thr.blur_rel) as i64).unwrap_or(0).max(model_blurry as i64);
            if model_blurry {
                o.blur_model = 1;
            }
            if note > o.blur_note {
                o.blur_note = note;
                o.blur_type = kind;
            }
            if ef == 1 || ef == 2 {
                o.flag_eyes = o.flag_eyes.max(ef);
            }
            o.flag_blur = o.flag_blur.max(bf);
            if let (Some(b), Some(m)) = (f.blink, min_blink.get(&k)) {
                pen += ((b - m) / 0.5).clamp(0.0, 1.0);
                pen_n += 1;
            }
            if let Some(r) = srel {
                srel_sum += r;
                srel_n += 1;
            }
            if let (true, Some(s)) = (f.lm, f.smile) {
                smile_sum += s;
                smile_n += 1;
            }
            o.faces.push((f.idx, k, srel, ef, bf, notes[i]));
        }
        if in_series {
            let eyes_ok = if pen_n > 0 {
                1.0 - pen / pen_n as f64
            } else {
                0.5
            };
            let face_rel = if srel_n > 0 {
                srel_sum / srel_n as f64
            } else {
                frame_rel
            };
            let smile = if smile_n > 0 {
                smile_sum / smile_n as f64
            } else {
                0.0
            };
            let feat = [eyes_ok, face_rel, frame_rel, smile, m5[t]];
            o.feat = Some(feat);
            o.score = Some(w.iter().zip(&feat).map(|(a, b)| a * b).sum());
        }
        out.push(o);
    }
    out
}

/// Sharpness of face `i` in frame `t` relative to the sharpest same face in frames t±1..NEIGHBOR_WIN with a similar position.
/// None when there is no such neighbour (e.g. a pose change): then we draw no conclusion about sharpness.
pub fn local_rel(faces: &[Vec<Face>], tracks: &[Vec<usize>], t: usize, i: usize) -> Option<f64> {
    let me = &faces[t][i];
    let s = me.sharp?;
    let lo = t.saturating_sub(NEIGHBOR_WIN);
    let hi = (t + NEIGHBOR_WIN).min(faces.len() - 1);
    let mut best: Option<f64> = None;
    for u in lo..=hi {
        if u == t {
            continue;
        }
        for (j, g) in faces[u].iter().enumerate() {
            if tracks[u][j] == tracks[t][i] && iou(&me.bbox, &g.bbox) >= NEIGHBOR_IOU {
                if let Some(gs) = g.sharp {
                    best = Some(best.map_or(gs, |b: f64| b.max(gs)));
                }
            }
        }
    }
    best.filter(|b| *b > 0.0).map(|b| (s / b).min(1.0))
}

/// Suggestion: the highest score among frames without a red eye flag and without a blur flag;
/// when there are none, we relax blur first, then eyes.
pub fn pick_best(outs: &[FrameOut]) -> Option<i64> {
    let tiers: [&dyn Fn(&FrameOut) -> bool; 3] = [
        &|o| o.flag_eyes < 2 && o.flag_blur == 0,
        &|o| o.flag_eyes < 2,
        &|_| true,
    ];
    for ok in tiers {
        let best = outs.iter().filter(|o| ok(o)).max_by(|a, b| {
            a.score
                .unwrap_or(-1.0)
                .total_cmp(&b.score.unwrap_or(-1.0))
        });
        if let Some(b) = best {
            return Some(b.photo_id);
        }
    }
    None
}

fn load_faces(c: &Connection, photo_id: i64) -> rusqlite::Result<Vec<Face>> {
    let mut q = c.prepare(
        "SELECT idx, x, y, w, h, landmarks_ok, blink_l, blink_r, smile, sharp, pb_sharp, pb_defocus, pb_motion, blur_dir
         FROM faces WHERE photo_id=?1 ORDER BY idx",
    )?;
    let rows = q.query_map(params![photo_id], |r| {
        let (bl, br): (Option<f64>, Option<f64>) = (r.get(6)?, r.get(7)?);
        Ok(Face {
            photo_id,
            idx: r.get(0)?,
            bbox: [
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)?,
            ],
            lm: r.get::<_, i64>(5)? != 0,
            blink: match (bl, br) {
                (Some(a), Some(b)) => Some((a + b) / 2.0),
                _ => None,
            },
            smile: r.get(8)?,
            sharp: r.get(9)?,
            bp: match (r.get::<_, Option<f64>>(10)?, r.get::<_, Option<f64>>(11)?, r.get::<_, Option<f64>>(12)?) {
                (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                _ => None,
            },
            bdir: r.get(13)?,
        })
    })?;
    rows.collect()
}

fn store(tx: &rusqlite::Transaction, outs: &[FrameOut]) -> rusqlite::Result<()> {
    for o in outs {
        tx.execute(
            "UPDATE photos SET flag_eyes=?2, flag_blur=?3, face_count=?4, score=?5, feat=?6, blur_note=?7, blur_type=?8, blur_model=?9 WHERE id=?1",
            params![
                o.photo_id,
                o.flag_eyes,
                o.flag_blur,
                o.face_count,
                o.score,
                o.feat.map(|f| serde_json::to_string(&f).unwrap()),
                o.blur_note,
                o.blur_type,
                o.blur_model
            ],
        )?;
        for (idx, track, srel, ef, bf, (note, kind)) in &o.faces {
            tx.execute(
                "UPDATE faces SET track=?3, sharp_rel=?4, eyes_flag=?5, blur_flag=?6, blur_note=?7, blur_type=?8 WHERE photo_id=?1 AND idx=?2",
                params![o.photo_id, idx, *track as i64, srel, ef, bf, note, kind],
            )?;
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct Stats {
    pub series_ranked: usize,
    pub singles: usize,
    pub waiting: usize,
}

/// Recomputes flags and suggestions for a folder. A series is computed only when all its frames have been analysed.
pub fn rank_dir(c: &mut Connection, dir_id: i64) -> Result<Stats, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let mut st = Stats::default();
    // series
    let series: Vec<i64> = {
        let mut q = c
            .prepare("SELECT id FROM series WHERE dir_id=?1 ORDER BY id")
            .map_err(e)?;
        let it = q.query_map(params![dir_id], |r| r.get(0)).map_err(e)?;
        it.collect::<rusqlite::Result<_>>().map_err(e)?
    };
    let weights = crate::learn::load_weights(c);
    let thr = Thresholds::for_level(crate::exposure::load_level(c));
    let tx = c.transaction().map_err(e)?;
    for sid in series {
        let frames: Vec<(i64, Option<i64>, Option<f64>, Option<f64>)> = {
            let mut q = tx
                .prepare("SELECT id, analysis_ver, global_sharp, m5 FROM photos WHERE series_id=?1 AND status='ok' ORDER BY series_pos")
                .map_err(e)?;
            let it = q
                .query_map(params![sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(e)?;
            it.collect::<rusqlite::Result<_>>().map_err(e)?
        };
        if frames.len() < 2
            || frames
                .iter()
                .any(|f| f.1 != Some(crate::worker::ANALYSIS_VER))
        {
            st.waiting += 1;
            continue;
        }
        let mut ins = Vec::new();
        for (id, _, g, m5) in &frames {
            ins.push(FrameIn {
                photo_id: *id,
                global_sharp: g.unwrap_or(0.0),
                faces: load_faces(&tx, *id).map_err(e)?,
                m5: *m5,
            });
        }
        let outs = rank_t(&ins, true, &weights, &thr);
        store(&tx, &outs).map_err(e)?;
        let best = pick_best(&outs);
        tx.execute(
            "UPDATE series SET suggested_photo_id=?2 WHERE id=?1",
            params![sid, best],
        )
        .map_err(e)?;
        st.series_ranked += 1;
    }
    // single photos (no series)
    let singles: Vec<(i64, Option<f64>)> = {
        let mut q = tx
            .prepare(
                "SELECT id, global_sharp FROM photos WHERE dir_id=?1 AND status='ok' AND series_id IS NULL AND analysis_ver=?2",
            )
            .map_err(e)?;
        let it = q
            .query_map(params![dir_id, crate::worker::ANALYSIS_VER], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(e)?;
        it.collect::<rusqlite::Result<_>>().map_err(e)?
    };
    for (id, g) in singles {
        let fin = [FrameIn {
            photo_id: id,
            global_sharp: g.unwrap_or(0.0),
            faces: load_faces(&tx, id).map_err(e)?,
            m5: None,
        }];
        let outs = rank_t(&fin, false, &crate::learn::DEFAULT_W, &thr);
        store(&tx, &outs).map_err(e)?;
        st.singles += 1;
    }
    // exposure and softness flags come from the stored measurements (nothing is decoded here)
    crate::exposure::flag_dir(&tx, dir_id, &thr).map_err(e)?;
    tx.commit().map_err(e)?;
    Ok(st)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(idx: i64, x: f64, blink: Option<f64>, sharp: f64) -> Face {
        Face {
            photo_id: 0,
            idx,
            bbox: [x, 0.2, 0.1, 0.15],
            lm: blink.is_some(),
            blink,
            smile: blink.map(|_| 0.0),
            sharp: Some(sharp),
            bp: None,
            bdir: None,
        }
    }

    #[test]
    fn sensitivity_levels_change_the_eye_flag() {
        use crate::exposure::{Level, Thresholds};
        let (gentle, balanced, strict) = (
            Thresholds::for_level(Level::Gentle),
            Thresholds::for_level(Level::Balanced),
            Thresholds::for_level(Level::Strict),
        );
        // a blink score between the gentle and the strict "maybe" limits
        let b = Some((strict.blink_maybe + gentle.blink_maybe) / 2.0);
        assert_eq!(eyes_flag_t(b, None, &gentle), 0, "gentle must not flag it");
        assert_ne!(eyes_flag_t(b, None, &strict), 0, "strict must flag it");
        assert!(balanced.blink_maybe >= strict.blink_maybe && balanced.blink_maybe <= gentle.blink_maybe);
    }

    #[test]
    fn iou_basics() {
        let a = [0.0, 0.0, 0.2, 0.2];
        assert!((iou(&a, &a) - 1.0).abs() < 1e-9);
        assert_eq!(iou(&a, &[0.5, 0.5, 0.1, 0.1]), 0.0);
        let half = iou(&a, &[0.1, 0.0, 0.2, 0.2]);
        assert!((half - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn tracks_follow_faces_and_split_when_far() {
        // two people: left x=0.1, right x=0.6; in frame 2 the order is reversed; in frame 3 a third appears
        let f1 = vec![face(0, 0.1, None, 1.0), face(1, 0.6, None, 1.0)];
        let f2 = vec![face(0, 0.61, None, 1.0), face(1, 0.11, None, 1.0)];
        let f3 = vec![
            face(0, 0.12, None, 1.0),
            face(1, 0.62, None, 1.0),
            face(2, 0.85, None, 1.0),
        ];
        let t = assign_tracks(&[f1, f2, f3]);
        assert_eq!(t[0], vec![0, 1]);
        assert_eq!(t[1], vec![1, 0]);
        assert_eq!(t[2], vec![0, 1, 2]);
    }

    #[test]
    fn tracks_do_not_merge_two_faces_into_one() {
        let f1 = vec![face(0, 0.10, None, 1.0)];
        let f2 = vec![face(0, 0.10, None, 1.0), face(1, 0.11, None, 1.0)];
        let t = assign_tracks(&[f1, f2]);
        assert_ne!(t[1][0], t[1][1]);
    }

    #[test]
    fn eye_flags_thresholds() {
        assert_eq!(eyes_flag(None, None), 3);
        assert_eq!(eyes_flag(Some(0.1), None), 0);
        assert_eq!(eyes_flag(Some(0.4), None), 1);
        assert_eq!(eyes_flag(Some(0.8), None), 2);
        // the same face has a similar squint in all frames: lower the flag
        assert_eq!(eyes_flag(Some(0.8), Some(0.75)), 1);
        assert_eq!(eyes_flag(Some(0.4), Some(0.38)), 0);
        // there is a frame with open eyes: the flag stays
        assert_eq!(eyes_flag(Some(0.8), Some(0.05)), 2);
    }

    fn fin(id: i64, g: f64, faces: Vec<Face>) -> FrameIn {
        FrameIn {
            photo_id: id,
            global_sharp: g,
            faces,
            m5: None,
        }
    }

    #[test]
    fn m5_scales_within_the_series_and_breaks_ties() {
        let mut frames = vec![
            fin(1, 100.0, vec![face(0, 0.3, Some(0.05), 200.0)]),
            fin(2, 100.0, vec![face(0, 0.3, Some(0.05), 200.0)]),
            fin(3, 100.0, vec![face(0, 0.3, Some(0.05), 200.0)]),
        ];
        // no model: every frame gets 0.5, the feature changes nothing
        assert_eq!(m5_rel(&frames), vec![0.5, 0.5, 0.5]);
        frames[0].m5 = Some(0.30);
        frames[1].m5 = Some(0.40);
        frames[2].m5 = Some(0.35);
        let r = m5_rel(&frames);
        assert!((r[0] - 0.0).abs() < 1e-9 && (r[1] - 1.0).abs() < 1e-9 && (r[2] - 0.5).abs() < 1e-9, "{r:?}");
        // identical frames otherwise: M5 decides
        let outs = rank(&frames, true);
        assert_eq!(pick_best(&outs), Some(2));
        // a spread below M5_MIN_RANGE is noise
        frames[1].m5 = Some(0.302);
        frames[2].m5 = Some(0.301);
        assert_eq!(m5_rel(&frames), vec![0.5, 0.5, 0.5]);
    }

    #[test]
    fn m5_never_beats_a_closed_eye_flag() {
        let mut frames = vec![
            fin(1, 100.0, vec![face(0, 0.3, Some(0.05), 200.0)]),
            fin(2, 100.0, vec![face(0, 0.3, Some(0.85), 200.0)]), // blink, but the best composition
        ];
        frames[0].m5 = Some(0.1);
        frames[1].m5 = Some(0.9);
        assert_eq!(pick_best(&rank(&frames, true)), Some(1));
    }

    #[test]
    fn blink_frame_is_flagged_and_not_suggested() {
        let frames = vec![
            fin(1, 100.0, vec![face(0, 0.3, Some(0.05), 200.0)]),
            fin(2, 100.0, vec![face(0, 0.3, Some(0.85), 200.0)]), // blink
            fin(3, 100.0, vec![face(0, 0.3, Some(0.08), 200.0)]),
        ];
        let o = rank(&frames, true);
        assert_eq!(o[1].flag_eyes, 2);
        assert_eq!(o[0].flag_eyes, 0);
        let best = o
            .iter()
            .max_by(|a, b| a.score.partial_cmp(&b.score).unwrap())
            .unwrap()
            .photo_id;
        assert_ne!(best, 2);
        assert!(o[1].score.unwrap() < o[0].score.unwrap());
    }

    #[test]
    fn blurry_face_is_flagged_relative_to_same_face() {
        let frames = vec![
            fin(1, 100.0, vec![face(0, 0.3, Some(0.05), 300.0)]),
            fin(2, 100.0, vec![face(0, 0.3, Some(0.05), 90.0)]), // 0.3 of the best frame's sharpness
            fin(3, 100.0, vec![face(0, 0.3, Some(0.05), 280.0)]),
        ];
        let o = rank(&frames, true);
        assert_eq!(o[1].flag_blur, 1);
        assert_eq!(o[0].flag_blur, 0);
        assert_eq!(o[2].flag_blur, 0);
    }

    fn fo(id: i64, eyes: i64, blur: i64, score: f64) -> FrameOut {
        FrameOut {
            photo_id: id,
            flag_eyes: eyes,
            flag_blur: blur,
            score: Some(score),
            ..Default::default()
        }
    }

    #[test]
    fn suggestion_avoids_flagged_frames_when_clean_exists() {
        // frame 1 has the highest score but closed eyes: the best clean one wins
        let outs = vec![fo(1, 2, 0, 0.9), fo(2, 0, 0, 0.7), fo(3, 0, 0, 0.6)];
        assert_eq!(pick_best(&outs), Some(2));
        // the clean one is only with blur: blur is relaxed before eyes
        let outs = vec![fo(1, 2, 0, 0.9), fo(2, 0, 1, 0.7), fo(3, 1, 0, 0.5)];
        assert_eq!(pick_best(&outs), Some(3)); // a yellow eye flag is better than blur
                                               // all with red eyes: take the best score
        let outs = vec![fo(1, 2, 0, 0.4), fo(2, 2, 0, 0.8)];
        assert_eq!(pick_best(&outs), Some(2));
        assert_eq!(pick_best(&[]), None);
    }

    #[test]
    fn pose_change_is_not_blur() {
        // the same person, but a different face position/size (pose change) and lower variance: no flag
        let mut other = face(0, 0.3, Some(0.05), 60.0);
        other.bbox = [0.33, 0.2, 0.06, 0.09]; // IoU < 0.6 relative to [0.3,0.2,0.1,0.15]
        let frames = vec![
            fin(1, 100.0, vec![face(0, 0.3, Some(0.05), 300.0)]),
            fin(2, 100.0, vec![other]),
            fin(3, 100.0, vec![face(0, 0.3, Some(0.05), 290.0)]),
        ];
        let o = rank(&frames, true);
        assert_eq!(o[1].flag_blur, 0);
    }

    #[test]
    fn mild_sharpness_drop_is_not_flagged() {
        let frames = vec![
            fin(1, 100.0, vec![face(0, 0.3, Some(0.05), 300.0)]),
            fin(2, 100.0, vec![face(0, 0.3, Some(0.05), 150.0)]), // 0.5: still just noise to the eye
            fin(3, 100.0, vec![face(0, 0.3, Some(0.05), 290.0)]),
        ];
        assert_eq!(rank(&frames, true)[1].flag_blur, 0);
    }

    #[test]
    fn sharpness_is_per_face_not_across_faces() {
        // two faces with very different absolute sharpness (like 23 vs 2747 from the plan), but constant in the series: no flags
        let mk = |id| {
            fin(
                id,
                100.0,
                vec![
                    face(0, 0.1, Some(0.05), 25.0),
                    face(1, 0.6, Some(0.05), 2700.0),
                ],
            )
        };
        let o = rank(&[mk(1), mk(2), mk(3)], true);
        assert!(o.iter().all(|x| x.flag_blur == 0));
    }

    #[test]
    fn single_photo_gets_absolute_eye_flag_only() {
        let o = rank(
            &[fin(1, 100.0, vec![face(0, 0.3, Some(0.9), 100.0)])],
            false,
        );
        assert_eq!(o[0].flag_eyes, 2);
        assert_eq!(o[0].flag_blur, 0);
        assert!(o[0].score.is_none());
    }

    #[test]
    fn frame_without_faces_uses_frame_sharpness_only() {
        let frames = vec![
            fin(1, 100.0, vec![]),
            fin(2, 50.0, vec![]),
            fin(3, 100.0, vec![]),
        ];
        let o = rank(&frames, true);
        assert!(o[1].score.unwrap() < o[0].score.unwrap());
        assert_eq!(o[0].face_count, 0);
    }

    // ---- face blur model rules ----
    fn mf(idx: i64, x: f64, w: f64, sharp: f64, p_sharp: f64, dir: f64) -> Face {
        Face { bbox: [x, 0.2, w, w * 1.3], bp: Some([p_sharp, (1.0 - p_sharp) * 0.8, (1.0 - p_sharp) * 0.2]), bdir: Some(dir), ..face(idx, x, None, sharp) }
    }
    fn fin_m(id: i64, faces: Vec<Face>) -> FrameIn {
        FrameIn { photo_id: id, global_sharp: 100.0, faces, m5: None }
    }

    #[test]
    fn model_defocus_next_to_a_sharp_face_is_depth_of_field_not_a_flag() {
        // a big sharp face and a smaller face behind it, defocused (the two-friends case)
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.12, 60.0, 0.6, 2.0), mf(1, 0.5, 0.10, 18.0, 0.01, 2.5)])], false);
        assert_eq!(o[0].flag_blur, 0);
        assert_eq!(o[0].blur_note, NOTE_DOF);
        assert_eq!(o[0].faces[1].5, (NOTE_DOF, 1));
        assert_eq!(o[0].faces[0].5, (0, 0));
    }

    #[test]
    fn model_small_sharpness_gap_keeps_the_flag_and_small_sharp_neighbour_removes_it() {
        // ratio 125/53 = 2.4 is below SHARPER_GAP: the blurry face stays flagged even though the model finds the other sharp
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.13, 125.0, 0.73, 1.5), mf(1, 0.5, 0.10, 53.0, 0.022, 2.3)])], false);
        assert_eq!(o[0].flag_blur, 1);
        // a clearly sharper neighbour without model output (under 90 px) still counts: it only removes the flag
        let mut small = mf(0, 0.1, 0.04, 150.0, 0.5, 1.5);
        small.bp = None;
        let o = rank(&[fin_m(1, vec![small, mf(1, 0.5, 0.10, 53.0, 0.022, 2.3)])], false);
        assert_eq!((o[0].flag_blur, o[0].blur_note), (0, NOTE_CHECK)); // the blurry face is the larger one: main face
    }

    #[test]
    fn model_all_faces_blurry_is_a_blur_flag() {
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.12, 20.0, 0.01, 2.0), mf(1, 0.5, 0.10, 18.0, 0.02, 2.5)])], false);
        assert_eq!(o[0].flag_blur, 1);
        assert_eq!(o[0].blur_model, 1);
        assert_eq!(o[0].blur_note, NOTE_BLURRY);
    }

    #[test]
    fn model_single_blurry_face_is_flagged_and_typed() {
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.12, 15.0, 0.005, 6.5)])], false);
        assert_eq!((o[0].flag_blur, o[0].blur_note, o[0].blur_type), (1, NOTE_BLURRY, 2));
    }

    #[test]
    fn model_below_threshold_or_without_output_gives_nothing() {
        let thr = Thresholds::default();
        // 1 - 0.05 = 0.95 < 0.97 (balanced)
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.12, 15.0, 0.05, 2.0)])], false);
        assert_eq!((o[0].flag_blur, o[0].blur_note), (0, 0));
        // no model output (face under 90 px or no model file)
        let mut f = mf(0, 0.1, 0.12, 15.0, 0.001, 2.0);
        f.bp = None;
        assert_eq!(model_notes(&[f], thr.blur_model), vec![(0, 0)]);
        // the strict level catches it
        let strict = Thresholds::for_level(crate::exposure::Level::Strict);
        assert_eq!(model_notes(&[mf(0, 0.1, 0.12, 15.0, 0.04, 2.0)], strict.blur_model)[0].0, NOTE_BLURRY);
    }

    #[test]
    fn model_main_face_blurry_while_smaller_is_sharp_is_a_check_not_a_flag() {
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.20, 15.0, 0.01, 2.0), mf(1, 0.6, 0.08, 80.0, 0.5, 2.0)])], false);
        assert_eq!((o[0].flag_blur, o[0].blur_note), (0, NOTE_CHECK));
    }

    #[test]
    fn model_directional_blur_next_to_a_sharp_face_is_a_check() {
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.12, 80.0, 0.5, 2.0), mf(1, 0.5, 0.10, 20.0, 0.01, 6.0)])], false);
        assert_eq!((o[0].flag_blur, o[0].blur_note, o[0].blur_type), (0, NOTE_CHECK, 2));
    }

    #[test]
    fn model_cross_face_comparison_never_creates_a_flag() {
        // very different absolute sharpness, but the model finds both sharp: nothing
        let o = rank(&[fin_m(1, vec![mf(0, 0.1, 0.12, 2700.0, 0.9, 2.0), mf(1, 0.5, 0.10, 23.0, 0.8, 2.0)])], false);
        assert_eq!((o[0].flag_blur, o[0].blur_note), (0, 0));
    }

    #[test]
    fn model_constant_depth_of_field_in_a_series_flags_nothing() {
        let fr = |id| fin_m(id, vec![mf(0, 0.1, 0.12, 60.0, 0.6, 2.0), mf(1, 0.5, 0.10, 18.0, 0.01, 2.5)]);
        let o = rank(&[fr(1), fr(2), fr(3)], true);
        assert!(o.iter().all(|x| x.flag_blur == 0 && x.blur_note == NOTE_DOF));
        assert!(pick_best(&o).is_some());
    }

    #[test]
    fn model_check_note_does_not_change_the_suggestion() {
        let mut a = fo(1, 0, 0, 0.9);
        a.blur_note = NOTE_CHECK;
        let b = fo(2, 0, 0, 0.5);
        assert_eq!(pick_best(&[a, b]), Some(1));
        // but a model blur flag does
        let mut c = fo(3, 0, 1, 0.95);
        c.blur_model = 1;
        assert_eq!(pick_best(&[c, fo(4, 0, 0, 0.5)]), Some(4));
    }
}
