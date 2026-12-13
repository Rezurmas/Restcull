//! SQLite: the schema from the plan (PLAN.md, item 4). Phase 1 uses only `dirs` and `photos`,
//! the other tables are created up front so later phases need no migration.
use rusqlite::Connection;
use std::path::Path;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS dirs(
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE COLLATE NOCASE,
    added_at INTEGER NOT NULL,
    scan_gen INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS photos(
    id INTEGER PRIMARY KEY,
    dir_id INTEGER NOT NULL REFERENCES dirs(id),
    path TEXT NOT NULL UNIQUE COLLATE NOCASE,
    name TEXT NOT NULL,
    order_key INTEGER NOT NULL DEFAULT 0,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    width INTEGER, height INTEGER,
    exif_ts INTEGER,
    dhash BLOB,
    global_sharp REAL,
    status TEXT NOT NULL DEFAULT 'ok',
    rating INTEGER,
    thumb_ok INTEGER NOT NULL DEFAULT 0,
    analysis_ver INTEGER,
    series_id INTEGER, series_pos INTEGER,
    seen_gen INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS photos_dir ON photos(dir_id, id);
CREATE INDEX IF NOT EXISTS photos_dir_order ON photos(dir_id, order_key, id);
CREATE TABLE IF NOT EXISTS faces(
    photo_id INTEGER NOT NULL REFERENCES photos(id),
    idx INTEGER NOT NULL,
    x REAL, y REAL, w REAL, h REAL,
    det_score REAL, landmarks_ok INTEGER,
    blink_l REAL, blink_r REAL, smile REAL, sharp REAL, track INTEGER,
    PRIMARY KEY(photo_id, idx)
);
CREATE TABLE IF NOT EXISTS series(
    id INTEGER PRIMARY KEY,
    dir_id INTEGER NOT NULL REFERENCES dirs(id),
    count INTEGER NOT NULL,
    suggested_photo_id INTEGER
);
CREATE TABLE IF NOT EXISTS decisions(
    id INTEGER PRIMARY KEY,
    series_id INTEGER NOT NULL,
    chosen_photo_id INTEGER NOT NULL,
    ts INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
"#;

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    // journal_mode returns a row, so it has to go through query_row
    conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.execute_batch(SCHEMA)?;
    migrate(&conn)?;
    Ok(conn)
}

fn has_column(c: &Connection, table: &str, col: &str) -> rusqlite::Result<bool> {
    let mut q = c.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = q.query_map([], |r| r.get::<_, String>(1))?;
    for n in names {
        if n? == col {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Additive migrations (ALTER TABLE ADD COLUMN), safe to run repeatedly.
/// v2 (phase 6): photo flags and score, face flags and relative sharpness.
fn migrate(c: &Connection) -> rusqlite::Result<()> {
    let old: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let adds: [(&str, &str, &str); 29] = [
        ("photos", "flag_eyes", "INTEGER NOT NULL DEFAULT 0"), // 0 none, 1 probably closed, 2 closed
        ("photos", "flag_blur", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "face_count", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "score", "REAL"),
        ("faces", "sharp_rel", "REAL"),
        ("faces", "eyes_flag", "INTEGER NOT NULL DEFAULT 3"), // 0 open, 1 probably closed, 2 closed, 3 unknown
        ("faces", "blur_flag", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "raw_path", "TEXT"), // v4: RAW file paired with a JPG (same base name); a RAW without JPG keeps its path in `path`
        ("photos", "feat", "TEXT"), // v3 (phase 9): frame features within a series [eyes_ok, face_sharpness, frame_sharpness, smile]
        // v5: colour label (xmp:Label: Red, Yellow, Green, Blue, Purple) and pick flag (database only:
        // no other program reads a pick from XMP); both independent of the star rating, as in Lightroom
        ("photos", "label", "TEXT"),
        ("photos", "pick", "INTEGER NOT NULL DEFAULT 0"),
        // v6: exposure and softness measured on the thumbnail (see exposure.rs); NULL until measured
        ("photos", "ev", "REAL"),
        ("photos", "clip_hi", "REAL"),
        ("photos", "clip_lo", "REAL"),
        ("photos", "edge", "REAL"),
        ("photos", "aniso", "REAL"),
        ("photos", "flag_exp", "INTEGER NOT NULL DEFAULT 0"), // 0 fine, 1 over-exposed, 2 under-exposed
        ("photos", "flag_soft", "INTEGER NOT NULL DEFAULT 0"), // 1 much softer than the sharpest frame of its series
        // v8: composition from the worker (analysis v2): the worker's JSON object, and its M5 suggestion score
        ("photos", "compo", "TEXT"),
        ("photos", "m5", "REAL"),
        // v9: face blur model (worker/blur.py, analysis v3): probabilities and the directional measure, and the
        // per-frame rule result (rank.rs): blur_note 0 none, 1 out of the focal plane, 2 check, 3 blurry;
        // blur_type 0 unknown, 1 defocus, 2 motion. On photos: the strongest note and its type.
        ("faces", "pb_sharp", "REAL"),
        ("faces", "pb_defocus", "REAL"),
        ("faces", "pb_motion", "REAL"),
        ("faces", "blur_dir", "REAL"),
        ("faces", "blur_note", "INTEGER NOT NULL DEFAULT 0"),
        ("faces", "blur_type", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "blur_note", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "blur_type", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "blur_model", "INTEGER NOT NULL DEFAULT 0"), // 1 when the blur flag comes (also) from the model
    ];
    for (t, col, def) in adds {
        if !has_column(c, t, col)? {
            c.execute(&format!("ALTER TABLE {t} ADD COLUMN {col} {def}"), [])?;
        }
    }
    // v7: a blown-out pixel now needs all three channels at 250+ (v6 counted one channel); measurements are redone by the next scan
    if old != 0 && old < 7 {
        c.execute("UPDATE photos SET ev=NULL, clip_hi=NULL, clip_lo=NULL, edge=NULL, aniso=NULL, flag_exp=0, flag_soft=0", [])?;
    }
    // never lower the version (a database opened by a newer build keeps its number)
    c.pragma_update(None, "user_version", old.max(SCHEMA_VERSION))
}

pub const SCHEMA_VERSION: i64 = 9;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_is_idempotent_and_adds_v6_columns() {
        let dir = std::env::temp_dir().join(format!("restcull-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.db");
        let _ = std::fs::remove_file(&p);
        drop(open(&p).unwrap());
        let c = open(&p).unwrap(); // second open runs the migration again
        assert!(has_column(&c, "photos", "label").unwrap());
        assert!(has_column(&c, "photos", "pick").unwrap());
        assert!(has_column(&c, "photos", "ev").unwrap());
        assert!(has_column(&c, "photos", "flag_soft").unwrap());
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrading_from_v6_clears_old_measurements_once() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        migrate(&c).unwrap();
        c.execute("INSERT INTO dirs(path, added_at) VALUES ('d', 0)", []).unwrap();
        c.execute(
            "INSERT INTO photos(id, dir_id, path, name, size, mtime_ns, ev, clip_hi, flag_exp) VALUES (1, 1, 'p', 'p', 1, 1, 1.5, 0.2, 1)",
            [],
        )
        .unwrap();
        // a database written by v6
        c.pragma_update(None, "user_version", 6).unwrap();
        migrate(&c).unwrap();
        let (ev, f): (Option<f64>, i64) = c.query_row("SELECT ev, flag_exp FROM photos WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((ev, f), (None, 0));
        // measured again, then opened again by the same version: kept
        c.execute("UPDATE photos SET ev=0.5 WHERE id=1", []).unwrap();
        migrate(&c).unwrap();
        let ev: Option<f64> = c.query_row("SELECT ev FROM photos WHERE id=1", [], |r| r.get(0)).unwrap();
        assert_eq!(ev, Some(0.5));
    }
}
