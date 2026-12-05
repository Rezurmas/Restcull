//! Phase 4: grouping photos into series. Photos go in the order (order_key, id); two neighbours join when
//! the difference of the numbers in their names is ≤ MAX_GAP and the Hamming distance of the 256-bit dHash is ≤ MAX_HAM. Joining is
//! transitive (a series is a contiguous run). Series ids are stable: an unchanged series keeps its id,
//! so the user's decisions do not lose their reference after a rescan.
use rusqlite::{params, Connection};
use std::collections::HashMap;

pub const MAX_GAP: i64 = 3;
pub const MAX_HAM: u32 = 72;

pub struct Row {
    pub id: i64,
    pub order_key: i64,
    pub dhash: Vec<u8>,
}

pub fn hamming(a: &[u8], b: &[u8]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum()
}

/// Returns the series (>= 2 photos) as lists of ids in input order.
pub fn group(rows: &[Row]) -> Vec<Vec<i64>> {
    let mut out: Vec<Vec<i64>> = Vec::new();
    let mut cur: Vec<i64> = Vec::new();
    for i in 0..rows.len() {
        if i > 0 {
            let (a, b) = (&rows[i - 1], &rows[i]);
            let linked = b.order_key - a.order_key <= MAX_GAP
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
                "SELECT id, order_key, dhash FROM photos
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
                })
            })
            .map_err(e)?;
        it.collect::<rusqlite::Result<_>>().map_err(e)?
    };
    let groups = group(&rows);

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
    let mut used: Vec<i64> = Vec::new();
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
        used.push(sid);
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
