//! Phase 6: eye and sharpness flags and the frame suggestion in a series.
//! Faces are chained between consecutive frames of a series by IoU (no identity recognition).
//! Sharpness is always relative (a face / the sharpest frame of the same face in the series); absolute values
//! are never shown anywhere. Nothing is rated or rejected automatically.
use rusqlite::{params, Connection};
use std::collections::HashMap;

pub const IOU_MIN: f64 = 0.4;
pub const BLINK_CLOSED: f64 = 0.50;
pub const BLINK_MAYBE: f64 = 0.35;
/// Blur flag: face sharpness relative to the sharpest face among neighbouring frames (±NEIGHBOR_WIN) in which the same
/// face has a similar position (IoU ≥ NEIGHBOR_IOU, i.e. a similar pose). The threshold was chosen by a blind visual check: the difference is
/// visible only below about 0.3; comparing with the whole track (an older version of the plan) gave 11% correct flags.
pub const BLUR_REL: f64 = 0.35;
pub const NEIGHBOR_WIN: usize = 2;
pub const NEIGHBOR_IOU: f64 = 0.6;
/// The eye flag in a series counts only when that face has clearly open eyes in some frame
/// (tells a blink from permanently squinting eyes / a lowered gaze).
pub const OPEN_REF_MARGIN: f64 = 0.15;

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
            cand.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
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
pub fn eyes_flag(blink: Option<f64>, min_in_track: Option<f64>) -> i64 {
    let Some(b) = blink else { return 3 };
    let raw = if b >= BLINK_CLOSED {
        2
    } else if b >= BLINK_MAYBE {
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
    pub face_count: i64,
    pub score: Option<f64>,
    pub feat: Option<[f64; 4]>,
    pub faces: Vec<(i64, usize, Option<f64>, i64, i64)>, // (idx, track, sharp_rel, eyes_flag, blur_flag)
}

pub struct FrameIn {
    pub photo_id: i64,
    pub global_sharp: f64,
    pub faces: Vec<Face>,
}

/// Computes flags and the score of every frame in a series. `in_series=false` (a single photo): only absolute eye flags, no score.
pub fn rank(frames: &[FrameIn], in_series: bool) -> Vec<FrameOut> {
    rank_w(frames, in_series, &crate::learn::DEFAULT_W)
}

pub fn rank_w(frames: &[FrameIn], in_series: bool, w: &[f64; 4]) -> Vec<FrameOut> {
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
        for (i, f) in fr.faces.iter().enumerate() {
            let k = tracks[t][i];
            let tl = len[&k];
            let min_b = if in_series && tl >= 2 {
                min_blink.get(&k).copied()
            } else {
                None
            };
            let ef = eyes_flag(f.blink, min_b);
            let srel = if in_series && tl >= 2 {
                local_rel(&faces, &tracks, t, i)
            } else {
                None
            };
            let bf = srel.map(|r| (r < BLUR_REL) as i64).unwrap_or(0);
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
            o.faces.push((f.idx, k, srel, ef, bf));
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
            let feat = [eyes_ok, face_rel, frame_rel, smile];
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
                .partial_cmp(&b.score.unwrap_or(-1.0))
                .unwrap()
        });
        if let Some(b) = best {
            return Some(b.photo_id);
        }
    }
    None
}

fn load_faces(c: &Connection, photo_id: i64) -> rusqlite::Result<Vec<Face>> {
    let mut q = c.prepare(
        "SELECT idx, x, y, w, h, landmarks_ok, blink_l, blink_r, smile, sharp FROM faces WHERE photo_id=?1 ORDER BY idx",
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
        })
    })?;
    rows.collect()
}

fn store(tx: &rusqlite::Transaction, outs: &[FrameOut]) -> rusqlite::Result<()> {
    for o in outs {
        tx.execute(
            "UPDATE photos SET flag_eyes=?2, flag_blur=?3, face_count=?4, score=?5, feat=?6 WHERE id=?1",
            params![o.photo_id, o.flag_eyes, o.flag_blur, o.face_count, o.score, o.feat.map(|f| serde_json::to_string(&f).unwrap())],
        )?;
        for (idx, track, srel, ef, bf) in &o.faces {
            tx.execute(
                "UPDATE faces SET track=?3, sharp_rel=?4, eyes_flag=?5, blur_flag=?6 WHERE photo_id=?1 AND idx=?2",
                params![o.photo_id, idx, *track as i64, srel, ef, bf],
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
    let tx = c.transaction().map_err(e)?;
    for sid in series {
        let frames: Vec<(i64, Option<i64>, Option<f64>)> = {
            let mut q = tx
                .prepare("SELECT id, analysis_ver, global_sharp FROM photos WHERE series_id=?1 AND status='ok' ORDER BY series_pos")
                .map_err(e)?;
            let it = q
                .query_map(params![sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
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
        for (id, _, g) in &frames {
            ins.push(FrameIn {
                photo_id: *id,
                global_sharp: g.unwrap_or(0.0),
                faces: load_faces(&tx, *id).map_err(e)?,
            });
        }
        let outs = rank_w(&ins, true, &weights);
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
        }];
        let outs = rank(&fin, false);
        store(&tx, &outs).map_err(e)?;
        st.singles += 1;
    }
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
        }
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
        }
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
}
