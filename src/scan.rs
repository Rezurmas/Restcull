//! Folder scan (phase 1): two passes. The first collects names and metadata (fast, gives the
//! total count for the progress bar), the second writes to the database in batches of 500.
//! Files that vanish during the scan are skipped, not treated as errors.
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const BATCH: usize = 500;

#[derive(Clone, Serialize, Default, Debug)]
pub struct Progress {
    pub phase: String, // "idle" | "scan" | "thumbs"
    pub dir_id: i64,
    pub done: u64,
    pub total: u64,
    pub new: u64,
    pub changed: u64,
    pub unchanged: u64,
    pub missing: u64,
    /// new photos whose rating or label came from an existing XMP sidecar
    pub imported: u64,
    pub skipped: u64,
    pub failed: u64,
    pub finished: bool,
    pub error: Option<String>,
}

struct Entry {
    path: String,
    /// RAW paired with a JPG (`path` then points at the JPG)
    raw: Option<String>,
    name: String,
    order_key: i64,
    size: i64,
    mtime_ns: i64,
}

/// The last group of digits in the name without extension (camera counter), e.g. P1011082 -> 1011082.
pub fn order_key(name: &str) -> i64 {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let mut digits = String::new();
    let mut last = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            last = std::mem::take(&mut digits);
        }
    }
    if !digits.is_empty() {
        last = digits;
    }
    last.chars()
        .take(18)
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

fn collect(root: &Path, skipped: &mut u64, extra_skip: &[String]) -> Vec<Entry> {
    let mut out = Vec::new();
    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            // our output folders (_rejected, _picks) are not material for culling
            !(e.depth() > 0
                && e.file_type().is_dir()
                && (crate::export::is_output_dir(&e.file_name().to_string_lossy())
                    || extra_skip
                        .iter()
                        .any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n))))
        });
    for e in walker {
        let e = match e {
            Ok(e) => e,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        };
        if !e.file_type().is_file() || !crate::raw::is_photo(e.path()) {
            continue;
        }
        let md = match e.metadata() {
            Ok(m) => m,
            Err(_) => {
                *skipped += 1; // the file vanished between listing and reading
                continue;
            }
        };
        let mtime_ns = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        let name = e.file_name().to_string_lossy().into_owned();
        out.push(Entry {
            path: e.path().to_string_lossy().into_owned(),
            raw: None,
            order_key: order_key(&name),
            name,
            size: md.len() as i64,
            mtime_ns,
        });
    }
    let mut out = pair_raw(out);
    // natural camera order: ids grow together with the number in the name
    out.sort_by(|a, b| {
        a.order_key
            .cmp(&b.order_key)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Joins files with the same base name in one folder: JPG + RAW is one photo (the JPG is the preview source,
/// the RAW travels with it on export and gets its own sidecar). A RAW without a JPG is a photo of its own.
fn pair_raw(entries: Vec<Entry>) -> Vec<Entry> {
    use std::collections::HashMap;
    let key = |e: &Entry| {
        let p = Path::new(&e.path);
        (
            p.parent()
                .map(|d| d.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
            p.file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
        )
    };
    let mut jpg: HashMap<(String, String), usize> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        if crate::raw::is_jpeg(Path::new(&e.path)) {
            jpg.entry(key(e)).or_insert(i);
        }
    }
    let mut attach: HashMap<usize, String> = HashMap::new();
    let mut drop = vec![false; entries.len()];
    for (i, e) in entries.iter().enumerate() {
        if crate::raw::is_raw(Path::new(&e.path)) {
            if let Some(&j) = jpg.get(&key(e)) {
                attach.entry(j).or_insert_with(|| e.path.clone());
                drop[i] = true;
            }
        }
    }
    entries
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !drop[*i])
        .map(|(i, mut e)| {
            e.raw = attach.remove(&i);
            e
        })
        .collect()
}

pub fn scan_dir(
    db: &Arc<Mutex<Connection>>,
    dir_id: i64,
    root: PathBuf,
    emit: &dyn Fn(&Progress),
) -> Result<Progress, String> {
    let mut p = Progress {
        phase: "scan".into(),
        dir_id,
        ..Default::default()
    };
    emit(&p);
    let extra = crate::export::output_names(&db.lock().unwrap());
    let entries = collect(&root, &mut p.skipped, &extra);
    p.total = entries.len() as u64;
    emit(&p);

    let gen: i64 = {
        let c = db.lock().unwrap();
        c.execute(
            "UPDATE dirs SET scan_gen = scan_gen + 1 WHERE id = ?1",
            params![dir_id],
        )
        .map_err(|e| e.to_string())?;
        c.query_row(
            "SELECT scan_gen FROM dirs WHERE id = ?1",
            params![dir_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?
    };

    for chunk in entries.chunks(BATCH) {
        {
            let mut c = db.lock().unwrap();
            let tx = c.transaction().map_err(|e| e.to_string())?;
            for e in chunk {
                let prev: Option<(i64, i64, i64, String)> = tx
                    .query_row(
                        "SELECT id, size, mtime_ns, status FROM photos WHERE path = ?1",
                        params![e.path],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .ok();
                match prev {
                    Some((_, _, _, ref st)) if st == "moved" => {} // moved by export: they do not return to the list
                    None => {
                        // first time we see this file: ratings and labels already in its sidecars
                        // (another program, or a deleted database) become the starting state
                        let m = crate::xmp::read_marks(&e.path, e.raw.as_deref());
                        tx.execute(
                            "INSERT INTO photos(dir_id, path, name, order_key, size, mtime_ns, status, seen_gen, raw_path, rating, label)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'ok', ?7, ?8, ?9, ?10)",
                            params![dir_id, e.path, e.name, e.order_key, e.size, e.mtime_ns, gen, e.raw, m.rating, m.label],
                        )
                        .map_err(|x| x.to_string())?;
                        p.new += 1;
                        if m.rating.is_some() || m.label.is_some() {
                            p.imported += 1;
                        }
                    }
                    Some((id, size, mtime, _)) if size == e.size && mtime == e.mtime_ns => {
                        tx.execute(
                            "UPDATE photos SET status='ok', seen_gen=?2, raw_path=?3 WHERE id=?1",
                            params![id, gen, e.raw],
                        )
                        .map_err(|x| x.to_string())?;
                        p.unchanged += 1;
                    }
                    Some((id, _, _, _)) => {
                        // file changed: everything computed from it is stale
                        tx.execute(
                            "UPDATE photos SET size=?2, mtime_ns=?3, status='ok', seen_gen=?4, raw_path=?5,
                                 thumb_ok=0, analysis_ver=NULL, dhash=NULL, width=NULL, height=NULL,
                                 global_sharp=NULL, series_id=NULL, series_pos=NULL,
                                 ev=NULL, clip_hi=NULL, clip_lo=NULL, edge=NULL, aniso=NULL,
                                 flag_exp=0, flag_soft=0
                             WHERE id=?1",
                            params![id, e.size, e.mtime_ns, gen, e.raw],
                        )
                        .map_err(|x| x.to_string())?;
                        tx.execute("DELETE FROM faces WHERE photo_id=?1", params![id])
                            .map_err(|x| x.to_string())?;
                        p.changed += 1;
                    }
                }
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        p.done += chunk.len() as u64;
        emit(&p);
    }

    // files that were not in this scan are marked missing (rows are not deleted)
    let missing = {
        let c = db.lock().unwrap();
        c.execute(
            "UPDATE photos SET status='missing' WHERE dir_id=?1 AND seen_gen<>?2 AND status='ok'",
            params![dir_id, gen],
        )
        .map_err(|e| e.to_string())?
    };
    p.missing = missing as u64;
    p.finished = true;
    emit(&p);
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(p: &str) -> Entry {
        Entry {
            path: p.into(),
            raw: None,
            name: p.into(),
            order_key: 0,
            size: 1,
            mtime_ns: 1,
        }
    }

    #[test]
    fn jpg_and_raw_with_same_stem_are_one_photo() {
        let v = pair_raw(vec![
            ent("C:/a/IMG_1.CR3"),
            ent("C:/a/img_1.jpg"),
            ent("C:/a/IMG_2.CR3"),
            ent("C:/b/IMG_1.CR3"),
            ent("C:/a/IMG_3.jpg"),
        ]);
        let names: Vec<(&str, Option<&str>)> = v
            .iter()
            .map(|e| (e.path.as_str(), e.raw.as_deref()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("C:/a/img_1.jpg", Some("C:/a/IMG_1.CR3")),
                ("C:/a/IMG_2.CR3", None),
                ("C:/b/IMG_1.CR3", None),
                ("C:/a/IMG_3.jpg", None)
            ]
        );
    }

    #[test]
    fn order_key_takes_last_digit_group() {
        assert_eq!(order_key("P1011082.JPG"), 1011082);
        assert_eq!(order_key("PB063115.JPG"), 63115);
        assert_eq!(order_key("IMG_0042 (2).jpg"), 2);
        assert_eq!(order_key("bez_cyfr.jpg"), 0);
    }

    #[test]
    fn new_photos_take_marks_from_existing_sidecars_once() {
        let dir = std::env::temp_dir().join(format!("restcull-scan-xmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photos = dir.join("photos");
        std::fs::create_dir_all(&photos).unwrap();
        for n in ["a1.jpg", "b2.jpg", "c3.jpg", "c3.ORF"] {
            std::fs::write(photos.join(n), b"x").unwrap();
        }
        std::fs::write(photos.join("a1.jpg.xmp"), "<rdf:Description xmp:Rating=\"3\" xmp:Label=\"Red\"/>").unwrap();
        // Lightroom style sidecar of a RAW+JPG pair (name.xmp), rejected
        std::fs::write(photos.join("c3.xmp"), "<rdf:Description xmp:Rating=\"-1\"/>").unwrap();
        let db = Arc::new(Mutex::new(crate::db::open(&dir.join("t.db")).unwrap()));
        db.lock().unwrap().execute("INSERT INTO dirs(id, path, added_at) VALUES (1, 'x', 0)", []).unwrap();
        let p = scan_dir(&db, 1, photos.clone(), &|_| {}).unwrap();
        assert_eq!((p.new, p.imported), (3, 2));
        let get = |name: &str| -> (Option<i64>, Option<String>) {
            db.lock().unwrap().query_row("SELECT rating, label FROM photos WHERE name=?1", [name], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
        };
        assert_eq!(get("a1.jpg"), (Some(3), Some("Red".into())));
        assert_eq!(get("b2.jpg"), (None, None));
        assert_eq!(get("c3.jpg"), (Some(-1), None));
        // a decision made in Restcull is not overwritten by the sidecar on the next scan
        db.lock().unwrap().execute("UPDATE photos SET rating=5 WHERE name='a1.jpg'", []).unwrap();
        let p = scan_dir(&db, 1, photos, &|_| {}).unwrap();
        assert_eq!((p.new, p.imported, p.unchanged), (0, 0, 3));
        assert_eq!(get("a1.jpg").0, Some(5));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
