//! Learning suggestion weights from user decisions (phase 9).
//! A decision = a series where exactly one frame has the highest rating and it is >= 4★ (the others lower or unrated).
//! Model: softmax over the frames of a series with score w·features (logistic regression choosing one of N), with an L2 penalty towards the default weights.
//! Learned weights are adopted only when cross-validation shows they choose no worse than the default weights.

use rusqlite::{params, Connection};
use serde::Serialize;

/// Number of frame features: [eyes_ok, rel_face_sharpness, rel_frame_sharpness, smile, m5_rel].
/// `m5_rel` is the M5 suggestion score (composition model, `worker/compo.py`) scaled to 0..1 within the series;
/// 0.5 for every frame when the model is missing, so it then changes nothing.
pub const NF: usize = 5;
pub type Feat = [f64; NF];
/// M5 has a small default weight: on real series it alone did not pick better than the other features, so it mostly
/// breaks near-ties; the learning below raises or lowers it from the user's own picks.
pub const DEFAULT_W: Feat = [0.5, 0.3, 0.2, 0.1, 0.15];
pub const MIN_DECISIONS: usize = 150;
const FOLDS: usize = 5;

pub struct Group {
    pub feats: Vec<Feat>,
    pub chosen: usize,
}

fn dot(w: &Feat, f: &Feat) -> f64 {
    w.iter().zip(f).map(|(a, b)| a * b).sum()
}

/// Do the weights pick exactly the indicated frame (a tie = a miss).
pub fn picks_chosen(w: &Feat, g: &Group) -> bool {
    let best = dot(w, &g.feats[g.chosen]);
    g.feats
        .iter()
        .enumerate()
        .all(|(i, f)| i == g.chosen || dot(w, f) < best - 1e-12)
}

/// Gradient descent for softmax with a penalty towards the default weights. The result is scaled so that the sum of |w| matches the default weights.
pub fn train(gs: &[&Group], prior: &Feat) -> Feat {
    let mut w = *prior;
    let n = gs.len().max(1) as f64;
    let (lr, lambda) = (0.5, 0.02);
    for _ in 0..800 {
        let mut grad = [0.0; NF];
        for g in gs {
            let s: Vec<f64> = g.feats.iter().map(|f| dot(&w, f) * 8.0).collect(); // temperature: features are in [0,1]
            let m = s.iter().cloned().fold(f64::MIN, f64::max);
            let e: Vec<f64> = s.iter().map(|x| (x - m).exp()).collect();
            let z: f64 = e.iter().sum();
            for k in 0..NF {
                let expect: f64 = g.feats.iter().zip(&e).map(|(f, ei)| f[k] * ei / z).sum();
                grad[k] += 8.0 * (expect - g.feats[g.chosen][k]);
            }
        }
        for k in 0..NF {
            w[k] -= lr * (grad[k] / n + lambda * (w[k] - prior[k]));
        }
    }
    let (sp, sw) = (
        prior.iter().map(|x| x.abs()).sum::<f64>(),
        w.iter().map(|x| x.abs()).sum::<f64>(),
    );
    if sw > 0.0 {
        for x in w.iter_mut() {
            *x *= sp / sw;
        }
    }
    w
}

/// Cross-validation: (accuracy of the default weights, accuracy of the learned weights) on groups outside the training set.
pub fn cross_validate(groups: &[Group], prior: &Feat) -> (f64, f64) {
    let (mut hit_d, mut hit_l, mut n) = (0usize, 0usize, 0usize);
    for fold in 0..FOLDS {
        let train_set: Vec<&Group> = groups
            .iter()
            .enumerate()
            .filter(|(i, _)| i % FOLDS != fold)
            .map(|(_, g)| g)
            .collect();
        let test_set: Vec<&Group> = groups
            .iter()
            .enumerate()
            .filter(|(i, _)| i % FOLDS == fold)
            .map(|(_, g)| g)
            .collect();
        if test_set.is_empty() || train_set.is_empty() {
            continue;
        }
        let w = train(&train_set, prior);
        hit_d += test_set.iter().filter(|g| picks_chosen(prior, g)).count();
        hit_l += test_set.iter().filter(|g| picks_chosen(&w, g)).count();
        n += test_set.len();
    }
    if n == 0 {
        (0.0, 0.0)
    } else {
        (hit_d as f64 / n as f64, hit_l as f64 / n as f64)
    }
}

#[derive(Serialize, Debug, Default)]
pub struct Report {
    pub decisions: usize,
    pub needed: usize,
    pub trained: bool,
    pub adopted: bool,
    pub cv_default: f64,
    pub cv_learned: f64,
    pub weights: Feat,
}

/// A stored feature or weight vector. Older versions stored 4 values (no M5): the missing one is `fill`.
pub fn parse_vec(s: &str, fill: f64) -> Option<Feat> {
    let v: Vec<f64> = serde_json::from_str(s).ok()?;
    match v.len() {
        NF => v.try_into().ok(),
        4 => Some([v[0], v[1], v[2], v[3], fill]),
        _ => None,
    }
}

pub fn load_weights(c: &Connection) -> Feat {
    c.query_row("SELECT value FROM settings WHERE key='weights'", [], |r| {
        r.get::<_, String>(0)
    })
    .ok()
    .and_then(|s| parse_vec(&s, DEFAULT_W[4]))
    .unwrap_or(DEFAULT_W)
}

/// Decisions from ratings: series where exactly one frame has the highest rating >= 4 and all frames have features.
pub fn collect_groups(c: &Connection, dir_id: i64) -> rusqlite::Result<Vec<Group>> {
    let mut q = c.prepare(
        "SELECT series_id, rating, feat FROM photos WHERE dir_id=?1 AND status='ok' AND series_id IS NOT NULL ORDER BY series_id, series_pos",
    )?;
    let rows = q.query_map(params![dir_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut groups = Vec::new();
    let mut cur: Option<i64> = None;
    let mut frames: Vec<(i64, Option<Feat>)> = Vec::new();
    let flush = |frames: &mut Vec<(i64, Option<Feat>)>, groups: &mut Vec<Group>| {
        if frames.len() >= 2 && frames.iter().all(|f| f.1.is_some()) {
            let max = frames.iter().map(|f| f.0).max().unwrap_or(0);
            let tops: Vec<usize> = frames
                .iter()
                .enumerate()
                .filter(|(_, f)| f.0 == max)
                .map(|(i, _)| i)
                .collect();
            if max >= 4 && tops.len() == 1 {
                groups.push(Group {
                    feats: frames.iter().map(|f| f.1.unwrap()).collect(),
                    chosen: tops[0],
                });
            }
        }
        frames.clear();
    };
    for row in rows {
        let (sid, rating, feat) = row?;
        if cur != Some(sid) {
            flush(&mut frames, &mut groups);
            cur = Some(sid);
        }
        let f = feat.and_then(|s| parse_vec(&s, 0.5));
        frames.push((rating.unwrap_or(0).max(0), f)); // rejected (-1) counts as unrated
    }
    flush(&mut frames, &mut groups);
    Ok(groups)
}

/// Learns weights from decisions and, unless cross-validation rules it out, saves them in `settings`.
/// `reset` restores the default weights. `min_decisions` allows testing on small data (default MIN_DECISIONS).
pub fn learn(
    c: &Connection,
    dir_id: i64,
    min_decisions: usize,
    reset: bool,
    dry_run: bool,
) -> Result<Report, String> {
    let e = |x: rusqlite::Error| x.to_string();
    if reset {
        c.execute("DELETE FROM settings WHERE key='weights'", [])
            .map_err(e)?;
        return Ok(Report {
            needed: min_decisions,
            weights: DEFAULT_W,
            ..Default::default()
        });
    }
    let groups = collect_groups(c, dir_id).map_err(e)?;
    let mut rep = Report {
        decisions: groups.len(),
        needed: min_decisions,
        weights: load_weights(c),
        ..Default::default()
    };
    if groups.len() < min_decisions.max(FOLDS * 2) {
        return Ok(rep);
    }
    let (cvd, cvl) = cross_validate(&groups, &DEFAULT_W);
    rep.trained = true;
    rep.cv_default = cvd;
    rep.cv_learned = cvl;
    if cvl >= cvd {
        let all: Vec<&Group> = groups.iter().collect();
        let w = train(&all, &DEFAULT_W);
        rep.weights = w;
        rep.adopted = !dry_run;
        if !dry_run {
            c.execute(
                "INSERT INTO settings(key, value) VALUES('weights', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![serde_json::to_string(&w).unwrap()],
            )
            .map_err(e)?;
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// deterministic pseudo-random generator (LCG) so the tests are repeatable
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f64) / ((1u64 << 31) as f64)
        }
    }

    fn synth(n: usize, hidden: Feat, noise: f64, seed: u64) -> Vec<Group> {
        let mut r = Lcg(seed);
        (0..n)
            .map(|_| {
                let feats: Vec<Feat> = (0..5)
                    .map(|_| [r.next(), r.next(), r.next(), r.next(), r.next()])
                    .collect();
                let best = (0..5)
                    .max_by(|&a, &b| {
                        let (sa, sb) = (
                            dot(&hidden, &feats[a]) + noise * r.next(),
                            dot(&hidden, &feats[b]) + noise * r.next(),
                        );
                        sa.total_cmp(&sb)
                    })
                    .unwrap();
                Group {
                    feats,
                    chosen: best,
                }
            })
            .collect()
    }

    #[test]
    fn learns_hidden_preference_better_than_defaults() {
        // a user who chooses mostly by smile and frame sharpness, and little by eyes
        let hidden = [0.05, 0.1, 0.35, 0.6, 0.0];
        let groups = synth(300, hidden, 0.0, 7);
        let (d, l) = cross_validate(&groups, &DEFAULT_W);
        assert!(
            l > d + 0.15,
            "learned {l:.2} should clearly beat default {d:.2}"
        );
        assert!(l > 0.8, "learned {l:.2}");
    }

    #[test]
    fn does_not_get_worse_when_user_matches_defaults() {
        let groups = synth(300, DEFAULT_W, 0.1, 11);
        let (d, l) = cross_validate(&groups, &DEFAULT_W);
        assert!(
            l >= d - 0.05,
            "learned {l:.2} should not be clearly worse than default {d:.2}"
        );
    }

    #[test]
    fn weights_keep_scale_and_ties_are_misses() {
        let groups = synth(100, [0.1, 0.1, 0.1, 0.7, 0.0], 0.0, 3);
        let all: Vec<&Group> = groups.iter().collect();
        let w = train(&all, &DEFAULT_W);
        let s: f64 = w.iter().map(|x| x.abs()).sum();
        let s0: f64 = DEFAULT_W.iter().sum();
        assert!((s - s0).abs() < 1e-9, "scale {s}");
        let tie = Group {
            feats: vec![[0.5; NF], [0.5; NF]],
            chosen: 0,
        };
        assert!(!picks_chosen(&DEFAULT_W, &tie));
    }

    fn db_with_series(n_series: usize, hidden: Feat) -> Connection {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute(
            "INSERT INTO dirs(id, path, added_at) VALUES (1, 'x', 0)",
            [],
        )
        .unwrap();
        let groups = synth(n_series, hidden, 0.0, 5);
        let mut id = 0;
        for (s, g) in groups.iter().enumerate() {
            for (p, f) in g.feats.iter().enumerate() {
                id += 1;
                let rating = if p == g.chosen {
                    Some(5)
                } else if p == (g.chosen + 1) % 5 {
                    Some(2)
                } else {
                    None
                };
                c.execute(
                    "INSERT INTO photos(id, dir_id, path, name, size, mtime_ns, rating, series_id, series_pos, feat) VALUES (?1,1,?2,?2,1,0,?3,?4,?5,?6)",
                    params![id, format!("p{id}"), rating, s as i64 + 1, p as i64, serde_json::to_string(f).unwrap()],
                )
                .unwrap();
            }
        }
        c
    }

    #[test]
    fn db_pipeline_gates_on_decision_count_and_adopts() {
        let few = db_with_series(40, [0.05, 0.1, 0.35, 0.6, 0.0]);
        let r = learn(&few, 1, MIN_DECISIONS, false, false).unwrap();
        assert_eq!((r.decisions, r.trained, r.adopted), (40, false, false));
        assert_eq!(load_weights(&few), DEFAULT_W);

        let many = db_with_series(200, [0.05, 0.1, 0.35, 0.6, 0.0]);
        let dry = learn(&many, 1, MIN_DECISIONS, false, true).unwrap();
        assert!(dry.trained && !dry.adopted);
        assert_eq!(load_weights(&many), DEFAULT_W, "a dry run does not save");
        let r = learn(&many, 1, MIN_DECISIONS, false, false).unwrap();
        assert!(
            r.trained && r.adopted && r.cv_learned > r.cv_default,
            "{r:?}"
        );
        assert_ne!(load_weights(&many), DEFAULT_W);
        learn(&many, 1, MIN_DECISIONS, true, false).unwrap();
        assert_eq!(
            load_weights(&many),
            DEFAULT_W,
            "reset restores the default weights"
        );
    }

    #[test]
    fn ambiguous_series_are_not_decisions() {
        let c = db_with_series(10, DEFAULT_W);
        // two frames with the same highest rating in series 1 => no decision
        c.execute(
            "UPDATE photos SET rating=5 WHERE series_id=1 AND series_pos IN (0,1)",
            [],
        )
        .unwrap();
        // series 2: highest rating 3 (< 4) => no decision
        c.execute("UPDATE photos SET rating=NULL WHERE series_id=2", [])
            .unwrap();
        c.execute(
            "UPDATE photos SET rating=3 WHERE series_id=2 AND series_pos=0",
            [],
        )
        .unwrap();
        assert_eq!(collect_groups(&c, 1).unwrap().len(), 8);
    }

    #[test]
    fn old_four_value_vectors_still_load() {
        assert_eq!(parse_vec("[0.1,0.2,0.3,0.4]", 0.5), Some([0.1, 0.2, 0.3, 0.4, 0.5]));
        assert_eq!(parse_vec("[1,2,3,4,5]", 0.5), Some([1.0, 2.0, 3.0, 4.0, 5.0]));
        assert_eq!(parse_vec("[1,2]", 0.5), None);
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO settings(key, value) VALUES('weights', '[0.4,0.3,0.2,0.1]')", []).unwrap();
        assert_eq!(load_weights(&c), [0.4, 0.3, 0.2, 0.1, DEFAULT_W[4]]);
    }

    #[test]
    fn learns_to_follow_m5_when_the_user_does() {
        // a user whose picks follow the composition score
        let groups = synth(300, [0.05, 0.05, 0.05, 0.05, 0.8], 0.0, 13);
        let (d, l) = cross_validate(&groups, &DEFAULT_W);
        assert!(l > d + 0.15, "learned {l:.2} should clearly beat default {d:.2}");
    }
}
