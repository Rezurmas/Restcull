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
    let adds: [(&str, &str, &str); 9] = [
        ("photos", "flag_eyes", "INTEGER NOT NULL DEFAULT 0"), // 0 none, 1 probably closed, 2 closed
        ("photos", "flag_blur", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "face_count", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "score", "REAL"),
        ("faces", "sharp_rel", "REAL"),
        ("faces", "eyes_flag", "INTEGER NOT NULL DEFAULT 3"), // 0 open, 1 probably closed, 2 closed, 3 unknown
        ("faces", "blur_flag", "INTEGER NOT NULL DEFAULT 0"),
        ("photos", "raw_path", "TEXT"), // v4: RAW file paired with a JPG (same base name); a RAW without JPG keeps its path in `path`
        ("photos", "feat", "TEXT"), // v3 (phase 9): frame features within a series [eyes_ok, face_sharpness, frame_sharpness, smile]
    ];
    for (t, col, def) in adds {
        if !has_column(c, t, col)? {
            c.execute(&format!("ALTER TABLE {t} ADD COLUMN {col} {def}"), [])?;
        }
    }
    c.pragma_update(None, "user_version", 4)
}
