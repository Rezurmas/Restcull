//! Phase 4: grouping photos into series. Photos go in the order (order_key, id); two neighbours join when
//! the difference of the numbers in their names is ≤ MAX_GAP and the Hamming distance of the 256-bit dHash is ≤ MAX_HAM. When the
//! EXIF times of the folder are trustworthy (see `dates_usable`), the time between the two shots (≤ MAX_DT seconds) replaces the
//! name rule: renamed files group and slow shooting of one scene does not. (A burst that straddles a wrap of the file
//! numbering, 9999 -> 0001, is still cut at the wrap, because neighbours are taken in file order.) Joining is
//! transitive (a series is a contiguous run). Series ids are stable: an unchanged series keeps its id,
//! so the user's decisions do not lose their reference after a rescan.
use rusqlite::{params, Connection};
use std::collections::HashMap;

pub const MAX_GAP: i64 = 3;
pub const MAX_HAM: u32 = 72;
/// Largest time between two neighbouring frames of a series (seconds), when the folder has usable EXIF times.
pub const MAX_DT: i64 = 8;

pub struct Row {
    pub id: i64,
    pub order_key: i64,
    pub dhash: Vec<u8>,
    /// EXIF capture time (unix seconds), when known
    pub ts: Option<i64>,
}

/// Are the capture times of this folder good enough to group by them? Needs times on at least 90 % of the frames, almost always
/// rising along the file order (a wrong camera clock or an edited batch breaks that), and not one single moment for everything.
pub fn dates_usable(rows: &[Row]) -> bool {
    if rows.len() < 2 {
        return false;
    }
    let ts: Vec<Option<i64>> = rows.iter().map(|r| r.ts.filter(|t| *t > 0)).collect();
    let known = ts.iter().flatten().count();
    if known * 10 < rows.len() * 9 {
        return false;
    }
    let (mut pairs, mut rising) = (0usize, 0usize);
    for w in ts.windows(2) {
        if let (Some(a), Some(b)) = (w[0], w[1]) {
            pairs += 1;
            if b >= a {
                rising += 1;
            }
        }
    }
    if pairs == 0 || rising * 20 < pairs * 19 {
        return false;
    }
    let (mn, mx) = (ts.iter().flatten().min().unwrap(), ts.iter().flatten().max().unwrap());
    mx - mn >= 60
}

pub fn hamming(a: &[u8], b: &[u8]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum()
}

/// Returns the series (>= 2 photos) as lists of ids in input order.
#[cfg(test)]
pub fn group(rows: &[Row]) -> Vec<Vec<i64>> {
    group_by(rows, dates_usable(rows))
}

/// `by_time`: use the time rule (see `dates_usable`). `regroup` decides it on every photo of the folder, not only on the ones
/// that already have a thumbnail, so a partly finished or partly failed run cannot flip the rule and renumber the series.
pub fn group_by(rows: &[Row], by_time: bool) -> Vec<Vec<i64>> {
    let mut out: Vec<Vec<i64>> = Vec::new();
    let mut cur: Vec<i64> = Vec::new();
    for i in 0..rows.len() {
        if i > 0 {
            let (a, b) = (&rows[i - 1], &rows[i]);
            // the time rule needs both times; a frame without one falls back to the name rule
            let near = match (by_time, a.ts, b.ts) {
                (true, Some(x), Some(y)) if x > 0 && y > 0 => (0..=MAX_DT).contains(&(y - x)),
                _ => b.order_key - a.order_key <= MAX_GAP,
            };
            let linked = near
                && a.dhash.len() == b.dhash.len()
                && !a.dhash.is_empty()
                && hamming(&a.dhash, &b.dhash) <= MAX_HAM;
            if !linked {
                if cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
            }
        }
        cur.push(rows[i].id);
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub series: usize,
    pub in_series: usize,
    pub kept_ids: usize,
}

pub fn regroup(c: &mut Connection, dir_id: i64) -> Result<Stats, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let rows: Vec<Row> = {
        let mut q = c
            .prepare(
                "SELECT id, order_key, dhash, exif_ts FROM photos
                 WHERE dir_id=?1 AND status='ok' AND thumb_ok=1 AND dhash IS NOT NULL
                 ORDER BY order_key, id",
            )
            .map_err(e)?;
        let it = q
            .query_map(params![dir_id], |r| {
                Ok(Row {
                    id: r.get(0)?,
                    order_key: r.get(1)?,
                    dhash: r.get(2)?,
                    ts: r.get(3)?,
                })
            })
            .map_err(e)?;
        it.collect::<rusqlite::Result<_>>().map_err(e)?
    };
    let by_time = {
        let mut q = c
            .prepare("SELECT id, order_key, exif_ts FROM photos WHERE dir_id=?1 AND status='ok' ORDER BY order_key, id")
            .map_err(e)?;
        let all: Vec<Row> = q
            .query_map(params![dir_id], |r| Ok(Row { id: r.get(0)?, order_key: r.get(1)?, dhash: Vec::new(), ts: r.get(2)? }))
            .map_err(e)?
            .collect::<rusqlite::Result<_>>()
            .map_err(e)?;
        dates_usable(&all)
    };
    let groups = group_by(&rows, by_time);

    // existing assignments: photo_id -> series_id and series sizes
    let mut old_of: HashMap<i64, i64> = HashMap::new();
    let mut old_count: HashMap<i64, usize> = HashMap::new();
    {
        let mut q = c
            .prepare("SELECT id, series_id FROM photos WHERE dir_id=?1 AND series_id IS NOT NULL")
            .map_err(e)?;
        let it = q
            .query_map(params![dir_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(e)?;
        for r in it {
            let (pid, sid) = r.map_err(e)?;
            old_of.insert(pid, sid);
            *old_count.entry(sid).or_insert(0) += 1;
        }
    }

    let tx = c.transaction().map_err(e)?;
    let mut st = Stats::default();
    let mut used: std::collections::HashSet<i64> = std::collections::HashSet::new();
    tx.execute("UPDATE photos SET series_id=NULL, series_pos=NULL WHERE dir_id=?1 AND series_id IS NOT NULL", params![dir_id])
        .map_err(e)?;
    for g in &groups {
        let first_old = old_of.get(&g[0]).copied();
        let same = first_old.filter(|sid| {
            old_count.get(sid).copied() == Some(g.len())
                && g.iter().all(|p| old_of.get(p) == Some(sid))
                && !used.contains(sid)
        });
        let sid = match same {
            Some(s) => {
                st.kept_ids += 1;
                tx.execute(
                    "UPDATE series SET count=?2 WHERE id=?1",
                    params![s, g.len() as i64],
                )
                .map_err(e)?;
                s
            }
            None => {
                tx.execute(
                    "INSERT INTO series(dir_id, count) VALUES (?1, ?2)",
                    params![dir_id, g.len() as i64],
                )
                .map_err(e)?;
                tx.last_insert_rowid()
            }
        };
        used.insert(sid);
        for (pos, pid) in g.iter().enumerate() {
            tx.execute(
                "UPDATE photos SET series_id=?2, series_pos=?3 WHERE id=?1",
                params![pid, sid, pos as i64],
            )
            .map_err(e)?;
        }
        st.series += 1;
        st.in_series += g.len();
    }
    // remove this folder's series that no longer exist
    let mut stale: Vec<i64> = Vec::new();
    {
        let mut q = tx
            .prepare("SELECT id FROM series WHERE dir_id=?1")
            .map_err(e)?;
        let it = q
            .query_map(params![dir_id], |r| r.get::<_, i64>(0))
            .map_err(e)?;
        for r in it {
            let id = r.map_err(e)?;
            if !used.contains(&id) {
                stale.push(id);
            }
        }
    }
    for id in stale {
        tx.execute("DELETE FROM series WHERE id=?1", params![id])
            .map_err(e)?;
    }
    tx.commit().map_err(e)?;
    Ok(st)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, key: i64, bits: u8) -> Row {
        // dHash is 32 bytes; number of set bits = bits (in the first bytes)
        let mut d = vec![0u8; 32];
        for i in 0..bits as usize {
            d[i / 8] |= 1 << (i % 8);
        }
        Row {
            id,
            order_key: key,
            dhash: d,
            ts: None,
        }
    }

    #[test]
    fn hamming_counts_bits() {
        assert_eq!(hamming(&[0xFF, 0x00], &[0x0F, 0xF0]), 8);
        assert_eq!(hamming(&[1, 2, 3], &[1, 2, 3]), 0);
    }

    #[test]
    fn links_close_numbers_and_similar_hashes_transitively() {
        // 1,2,3 similar (every adjacent pair ≤ 48), 3→4 numbering gap of 10, 4,5 similar
        let rows = vec![
            row(1, 100, 0),
            row(2, 101, 30),
            row(3, 102, 60),
            row(4, 112, 60),
            row(5, 113, 60),
        ];
        let g = group(&rows);
        assert_eq!(g, vec![vec![1, 2, 3], vec![4, 5]]);
    }

    #[test]
    fn different_scene_breaks_series_even_with_adjacent_numbers() {
        let rows = vec![row(1, 1, 0), row(2, 2, 73), row(3, 3, 73)];
        assert_eq!(group(&rows), vec![vec![2, 3]]);
    }

    #[test]
    fn gap_boundary_is_inclusive_three() {
        assert_eq!(group(&[row(1, 10, 0), row(2, 13, 0)]), vec![vec![1, 2]]);
        assert!(group(&[row(1, 10, 0), row(2, 14, 0)]).is_empty());
    }

    #[test]
    fn singletons_and_empty_input() {
        assert!(group(&[]).is_empty());
        assert!(group(&[row(1, 1, 0)]).is_empty());
        assert!(group(&[row(1, 1, 0), row(2, 50, 0), row(3, 99, 0)]).is_empty());
    }

    #[test]
    fn missing_dhash_never_links() {
        let mut a = row(1, 1, 0);
        a.dhash = vec![];
        assert!(group(&[a, row(2, 2, 0)]).is_empty());
    }

    fn timed(id: i64, key: i64, bits: u8, ts: i64) -> Row {
        Row { ts: Some(ts), ..row(id, key, bits) }
    }

    /// a folder with plausible times: shots every few minutes plus bursts
    fn spread(mut rows: Vec<Row>) -> Vec<Row> {
        rows.push(timed(900, 900, 0, 1_000_000));
        rows.push(timed(901, 901, 200, 1_000_300));
        rows
    }

    #[test]
    fn time_rule_groups_renamed_files_and_splits_slow_shots() {
        // names far apart (a renamed copy) but 2 s apart: one series; names adjacent but 5 minutes apart: not linked
        let rows = spread(vec![
            timed(1, 10, 0, 100_000),
            timed(2, 500, 5, 100_002),
            timed(3, 501, 5, 100_300),
            timed(4, 502, 5, 100_302),
        ]);
        assert!(dates_usable(&rows));
        assert_eq!(group(&rows), vec![vec![1, 2], vec![3, 4]]);
        // the same frames without times follow the name rule: 1 and 2 are 490 numbers apart
        let plain: Vec<Row> = rows.iter().map(|r| Row { ts: None, ..row(r.id, r.order_key, 0) }).collect();
        assert!(!dates_usable(&plain));
        assert_eq!(group(&plain), vec![vec![2, 3, 4], vec![900, 901]]);
    }

    #[test]
    fn time_rule_still_needs_similar_pictures() {
        let rows = spread(vec![timed(1, 1, 0, 100_000), timed(2, 2, 100, 100_001), timed(3, 3, 100, 100_002)]);
        assert_eq!(group(&rows), vec![vec![2, 3]]);
    }

    #[test]
    fn untrustworthy_dates_fall_back_to_names() {
        // a clock that runs backwards along the file order
        let back: Vec<Row> = (0..20).map(|i| timed(i + 1, i + 1, 0, 1_000_000 - i * 100)).collect();
        assert!(!dates_usable(&back));
        assert_eq!(group(&back).len(), 1); // names 1..20 are all adjacent
        // everything at one moment
        let stuck: Vec<Row> = (0..20).map(|i| timed(i + 1, i * 10, 0, 1_000_000)).collect();
        assert!(!dates_usable(&stuck));
        assert!(group(&stuck).is_empty()); // names 10 apart, no time rule
        // a quarter of the frames without a time
        let holes: Vec<Row> = (0..20).map(|i| if i % 4 == 0 { row(i + 1, i, 0) } else { timed(i + 1, i, 0, 1_000_000 + i * 100) }).collect();
        assert!(!dates_usable(&holes));
        // single frame, and zero time
        assert!(!dates_usable(&[timed(1, 1, 0, 5)]));
        let zero: Vec<Row> = (0..10).map(|i| timed(i + 1, i, 0, 0)).collect();
        assert!(!dates_usable(&zero));
    }

    #[test]
    fn one_missing_time_uses_the_name_rule_for_that_pair() {
        // 20 frames 100 s apart (nothing links them), then three neighbours where the middle one has no time
        let mut rows: Vec<Row> = (0..20).map(|i| timed(i + 1, i * 100, 200, 100_000 + i * 100)).collect();
        rows.push(timed(50, 5000, 0, 200_000));
        rows.push(row(51, 5001, 0));
        rows.push(timed(52, 5002, 0, 200_003));
        // 22 of 23 frames have a time (96 %): the folder is usable, the pair with the gap falls back to names
        assert!(dates_usable(&rows));
        assert_eq!(group(&rows), vec![vec![50, 51, 52]]);
    }

    fn mem() -> Connection {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute("INSERT INTO dirs(path, added_at) VALUES ('d', 0)", [])
            .unwrap();
        c
    }

    fn put(c: &Connection, id: i64, key: i64, bits: u8) {
        let r = row(id, key, bits);
        c.execute(
            "INSERT INTO photos(id, dir_id, path, name, order_key, size, mtime_ns, status, thumb_ok, dhash)
             VALUES (?1, 1, ?2, ?2, ?3, 1, 1, 'ok', 1, ?4)",
            params![id, format!("p{id}"), key, r.dhash],
        )
        .unwrap();
    }

    #[test]
    fn regroup_keeps_stable_ids_and_updates_on_change() {
        let mut c = mem();
        for (id, key) in [(1, 1), (2, 2), (3, 3), (4, 50), (5, 51)] {
            put(&c, id, key, 0);
        }
        let s1 = regroup(&mut c, 1).unwrap();
        assert_eq!((s1.series, s1.in_series), (2, 5));
        let sid_a: i64 = c
            .query_row("SELECT series_id FROM photos WHERE id=1", [], |r| r.get(0))
            .unwrap();
        let sid_b: i64 = c
            .query_row("SELECT series_id FROM photos WHERE id=4", [], |r| r.get(0))
            .unwrap();
        // regrouping without changes: the same ids
        let s2 = regroup(&mut c, 1).unwrap();
        assert_eq!(s2.kept_ids, 2);
        assert_eq!(
            c.query_row::<i64, _, _>("SELECT series_id FROM photos WHERE id=1", [], |r| r.get(0))
                .unwrap(),
            sid_a
        );
        // adding photo 52 to the second series changes its composition: it gets a new id, the first stays
        put(&c, 6, 52, 0);
        regroup(&mut c, 1).unwrap();
        assert_eq!(
            c.query_row::<i64, _, _>("SELECT series_id FROM photos WHERE id=1", [], |r| r.get(0))
                .unwrap(),
            sid_a
        );
        let new_b: i64 = c
            .query_row("SELECT series_id FROM photos WHERE id=6", [], |r| r.get(0))
            .unwrap();
        assert_ne!(new_b, sid_b);
        assert_eq!(
            c.query_row::<i64, _, _>("SELECT count FROM series WHERE id=?1", [new_b], |r| r
                .get(0))
                .unwrap(),
            3
        );
        // the old second series is removed
        assert_eq!(
            c.query_row::<i64, _, _>("SELECT COUNT(*) FROM series", [], |r| r.get(0))
                .unwrap(),
            2
        );
        // a photo disappears: the series shrinks
        c.execute("UPDATE photos SET status='missing' WHERE id IN (4,5,6)", [])
            .unwrap();
        let s = regroup(&mut c, 1).unwrap();
        assert_eq!(s.series, 1);
        assert_eq!(
            c.query_row::<i64, _, _>(
                "SELECT COUNT(*) FROM photos WHERE series_id IS NOT NULL",
                [],
                |r| r.get(0)
            )
            .unwrap(),
            3
        );
        // positions in the series are consecutive from 0
        let pos: Vec<i64> = c
            .prepare("SELECT series_pos FROM photos WHERE series_id IS NOT NULL ORDER BY order_key")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        assert_eq!(pos, vec![0, 1, 2]);
    }
}
