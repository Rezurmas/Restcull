//! Export (phase 8): moving rejected photos to `_rejected` and copying the best to `_picks`.
//! Rules: nothing is deleted or overwritten; operations work only inside the working folder;
//! the `.xmp` file travels with the photo; name collisions get a suffix ` (2)`, ` (3)`...

use crate::xmp::sidecars;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const REJECTED_DIR: &str = "_rejected";
pub const PICKS_DIR: &str = "_picks";

/// Where and under what name to save the result. Empty fields = the photo folder and the default name.
#[derive(serde::Deserialize, Default, Clone, Debug)]
pub struct Dest {
    pub parent: Option<String>,
    pub name: Option<String>,
}

/// A single folder name: no separators or characters forbidden on Windows, no `.` or `..`.
pub fn valid_name(n: &str) -> bool {
    let t = n.trim();
    !t.is_empty()
        && t != "."
        && t != ".."
        && t.len() <= 100
        && !t.ends_with('.')
        && !t
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
}

fn resolve(root: &Path, d: &Dest, default: &str) -> Result<PathBuf, String> {
    let name = match d.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) if valid_name(n) => n.to_string(),
        Some(n) => return Err(format!("invalid folder name: “{n}”")),
        None => default.to_string(),
    };
    let parent = match d.parent.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => {
            let p = PathBuf::from(p.trim_end_matches(['\\', '/']));
            if !p.is_absolute() {
                return Err("the destination folder must be a full path".into());
            }
            p
        }
        None => root.to_path_buf(),
    };
    let out = parent.join(name);
    if out == root {
        return Err("the destination folder cannot be the photo folder".into());
    }
    Ok(out)
}

/// Custom output folder names remembered in the database so the scan does not treat them as photos.
pub fn output_names(c: &Connection) -> Vec<String> {
    c.query_row(
        "SELECT value FROM settings WHERE key='output_dirs'",
        [],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|s| serde_json::from_str(&s).ok())
    .unwrap_or_default()
}

fn remember_output(c: &Connection, name: &str) {
    let mut v = output_names(c);
    if !v.iter().any(|x| x.eq_ignore_ascii_case(name)) && !is_output_dir(name) {
        v.push(name.to_string());
        let _ = c.execute(
            "INSERT INTO settings(key, value) VALUES('output_dirs', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![serde_json::to_string(&v).unwrap_or_default()],
        );
    }
}

/// Folder names skipped by the scan (our own outputs, not material for culling).
pub fn is_output_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case(REJECTED_DIR) || name.eq_ignore_ascii_case(PICKS_DIR)
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Summary {
    pub action: String,
    pub dry_run: bool,
    pub candidates: usize,
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub folder: String,
    pub errors: Vec<String>,
}

/// A free name in the folder: `a.jpg`, then `a (2).jpg`, `a (3).jpg`...
pub fn unique_dest(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|s| s.to_str());
    for n in 2.. {
        let cand = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let c = dir.join(cand);
        if !c.exists() {
            return c;
        }
    }
    unreachable!()
}

fn inside(root: &Path, p: &Path) -> bool {
    match (fs::canonicalize(root), fs::canonicalize(p)) {
        (Ok(r), Ok(p)) => p.starts_with(r),
        _ => false,
    }
}

/// Moves a file without overwriting. Same volume: `rename`; if `rename` fails: copy + size check, only then
/// delete the source (the only "deletion": the source disappears because it has just been verified in the new place).
fn move_file(src: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        return Err("destination occupied".into());
    }
    if fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    let want = fs::metadata(src).map_err(|e| e.to_string())?.len();
    fs::copy(src, dest).map_err(|e| e.to_string())?;
    let got = fs::metadata(dest).map_err(|e| e.to_string())?.len();
    if got != want {
        let _ = fs::remove_file(dest);
        return Err(format!("incomplete copy ({got} of {want} B), source kept"));
    }
    fs::remove_file(src).map_err(|e| e.to_string())
}

struct Row {
    id: i64,
    path: String,
    raw: Option<String>,
    name: String,
}

/// A free pair of names (photo + paired RAW) in the destination folder: `a.jpg`/`a.CR3`, then `a (2).jpg`/`a (2).CR3`...
fn unique_set(dir: &Path, name: &str, raw: Option<&str>) -> (PathBuf, Option<PathBuf>) {
    let raw_ext = raw.and_then(|r| {
        Path::new(r)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_string)
    });
    let raw_for = |p: &Path| raw_ext.as_ref().map(|e| p.with_extension(e));
    let first = unique_dest(dir, name);
    let mut cand = first;
    loop {
        match raw_for(&cand) {
            Some(r) if r.exists() => {
                // RAW collision: look for the next free variant of the photo name
                let stem = cand
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut n = 2;
                loop {
                    let p = Path::new(&stem);
                    let (s, e) = (
                        p.file_stem().and_then(|x| x.to_str()).unwrap_or(&stem),
                        p.extension().and_then(|x| x.to_str()),
                    );
                    let base = s.rsplit_once(" (").map(|(a, _)| a).unwrap_or(s);
                    let c = dir.join(match e {
                        Some(e) => format!("{base} ({n}).{e}"),
                        None => format!("{base} ({n})"),
                    });
                    let free = !c.exists() && raw_for(&c).is_none_or(|r| !r.exists());
                    if free {
                        cand = c;
                        break;
                    }
                    n += 1;
                }
            }
            r => return (cand, r),
        }
    }
}

fn load(
    c: &Connection,
    dir_id: i64,
    cond: &str,
) -> rusqlite::Result<(String, Vec<Row>)> {
    let root: String = c.query_row("SELECT path FROM dirs WHERE id=?1", params![dir_id], |r| {
        r.get(0)
    })?;
    let sql = format!("SELECT id, path, raw_path, name FROM photos WHERE dir_id=?1 AND status='ok' AND ({cond}) ORDER BY order_key, id");
    let mut q = c.prepare(&sql)?;
    let rows = q
        .query_map(params![dir_id], |r| {
            Ok(Row {
                id: r.get(0)?,
                path: r.get(1)?,
                raw: r.get(2)?,
                name: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((root, rows))
}

/// Rejected (`rating = -1`) are moved to `<folder>/_rejected`. The photo gets `status='moved'` and a new path.
pub fn move_rejected(
    c: &Connection,
    dir_id: i64,
    dry_run: bool,
    dest: &Dest,
) -> Result<Summary, String> {
    let (root, rows) = load(c, dir_id, "rating = -1").map_err(|e| e.to_string())?;
    let root = PathBuf::from(root);
    let out = resolve(&root, dest, REJECTED_DIR)?;
    let mut s = Summary {
        action: "move_rejected".into(),
        dry_run,
        candidates: rows.len(),
        folder: out.to_string_lossy().into(),
        ..Default::default()
    };
    if dry_run || rows.is_empty() {
        return Ok(s);
    }
    fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    if let Some(n) = out.file_name().and_then(|n| n.to_str()) {
        remember_output(c, n);
    }
    for r in rows {
        let src = PathBuf::from(&r.path);
        if !src.is_file() || !inside(&root, &src) {
            s.skipped += 1;
            continue;
        }
        let (dest, raw_dest) = unique_set(&out, &r.name, r.raw.as_deref());
        match move_file(&src, &dest) {
            Ok(()) => {
                // the paired RAW and all sidecars follow the photo under the new names
                let mut new_raw = None;
                if let (Some(rs), Some(rd)) = (r.raw.as_deref(), raw_dest.as_ref()) {
                    let rs = PathBuf::from(rs);
                    if rs.is_file() && inside(&root, &rs) {
                        match move_file(&rs, rd) {
                            Ok(()) => new_raw = Some(rd.to_string_lossy().into_owned()),
                            Err(e) => s.errors.push(format!("{}: RAW not moved: {e}", r.name)),
                        }
                    }
                }
                let dp = dest.to_string_lossy().into_owned();
                for (xs, xd) in sidecars(&r.path, r.raw.as_deref())
                    .into_iter()
                    .zip(sidecars(&dp, new_raw.as_deref()))
                {
                    if xs.is_file() {
                        if let Err(e) = move_file(&xs, &xd) {
                            s.errors.push(format!("{}: sidecar not moved: {e}", r.name));
                        }
                    }
                }
                let np = dp;
                let nn = dest
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(r.name.clone());
                match c.execute(
                    "UPDATE photos SET status='moved', path=?2, name=?3, raw_path=?4, series_id=NULL, series_pos=NULL WHERE id=?1",
                    params![r.id, np, nn, new_raw],
                ) {
                    Ok(_) => s.done += 1,
                    Err(e) => {
                        s.failed += 1;
                        s.errors.push(format!("{}: database: {e}", r.name));
                    }
                }
            }
            Err(e) => {
                s.failed += 1;
                s.errors.push(format!("{}: {e}", r.name));
            }
        }
    }
    s.errors.truncate(20);
    Ok(s)
}

/// Copies photos rated >= `min` (None: the rating does not count) and, with `picked`, the photos marked as a pick
/// to `<folder>/_picks` (with the sidecar). Rejected photos are never copied. Originals stay in place.
pub fn copy_picks(
    c: &Connection,
    dir_id: i64,
    min: Option<i64>,
    picked: bool,
    dry_run: bool,
    dest: &Dest,
) -> Result<Summary, String> {
    if min.is_some_and(|m| !(1..=5).contains(&m)) {
        return Err("minimum rating must be in the range 1..5".into());
    }
    let mut cond = min.map_or("0".to_string(), |m| format!("rating >= {m}"));
    if picked {
        cond += " OR (pick = 1 AND COALESCE(rating, 0) <> -1)";
    }
    let (root, rows) = load(c, dir_id, &cond).map_err(|e| e.to_string())?;
    let root = PathBuf::from(root);
    let out = resolve(&root, dest, PICKS_DIR)?;
    let mut s = Summary {
        action: "copy_picks".into(),
        dry_run,
        candidates: rows.len(),
        folder: out.to_string_lossy().into(),
        ..Default::default()
    };
    if dry_run || rows.is_empty() {
        return Ok(s);
    }
    fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    if let Some(n) = out.file_name().and_then(|n| n.to_str()) {
        remember_output(c, n);
    }
    for r in rows {
        let src = PathBuf::from(&r.path);
        if !src.is_file() {
            s.skipped += 1;
            continue;
        }
        // the same file copied earlier (same name and size) is not copied a second time
        let same = out.join(&r.name);
        if same.is_file()
            && fs::metadata(&same).map(|m| m.len()).ok() == fs::metadata(&src).map(|m| m.len()).ok()
        {
            s.skipped += 1;
            continue;
        }
        let (dest, raw_dest) = unique_set(&out, &r.name, r.raw.as_deref());
        match fs::copy(&src, &dest) {
            Ok(_) => {
                let mut new_raw = None;
                if let (Some(rs), Some(rd)) = (r.raw.as_deref(), raw_dest.as_ref()) {
                    match fs::copy(rs, rd) {
                        Ok(_) => new_raw = Some(rd.to_string_lossy().into_owned()),
                        Err(e) => s.errors.push(format!("{}: RAW not copied: {e}", r.name)),
                    }
                }
                let dp = dest.to_string_lossy().into_owned();
                for (xs, xd) in sidecars(&r.path, r.raw.as_deref())
                    .into_iter()
                    .zip(sidecars(&dp, new_raw.as_deref()))
                {
                    if xs.is_file() {
                        let _ = fs::copy(&xs, &xd);
                    }
                }
                s.done += 1;
            }
            Err(e) => {
                s.failed += 1;
                s.errors.push(format!("{}: {e}", r.name));
            }
        }
        let _ = r.id;
    }
    s.errors.truncate(20);
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xmp::sidecar_path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(tag: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("restcull_export_{tag}_{n}"));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn setup(root: &Path, files: &[(&str, Option<i64>)]) -> Connection {
        let c = crate::db::open(&root.join("t.db")).unwrap();
        c.execute(
            "INSERT INTO dirs(id, path, added_at) VALUES (1, ?1, 0)",
            params![root.join("in").to_string_lossy()],
        )
        .unwrap();
        fs::create_dir_all(root.join("in")).unwrap();
        for (i, (n, r)) in files.iter().enumerate() {
            let p = root.join("in").join(n);
            fs::write(&p, format!("jpeg-{n}")).unwrap();
            c.execute(
                "INSERT INTO photos(id, dir_id, path, name, size, mtime_ns, rating) VALUES (?1, 1, ?2, ?3, 10, 0, ?4)",
                params![i as i64 + 1, p.to_string_lossy(), n, r],
            )
            .unwrap();
        }
        c
    }

    #[test]
    fn unique_dest_adds_suffix() {
        let d = tmp("uniq");
        assert_eq!(unique_dest(&d, "a.jpg"), d.join("a.jpg"));
        fs::write(d.join("a.jpg"), "x").unwrap();
        assert_eq!(unique_dest(&d, "a.jpg"), d.join("a (2).jpg"));
        fs::write(d.join("a (2).jpg"), "x").unwrap();
        assert_eq!(unique_dest(&d, "a.jpg"), d.join("a (3).jpg"));
    }

    #[test]
    fn move_rejected_moves_only_rejected_with_sidecar_and_never_deletes() {
        let root = tmp("mv");
        let c = setup(
            &root,
            &[
                ("a.jpg", Some(-1)),
                ("b.jpg", Some(5)),
                ("c.jpg", None),
                ("d.jpg", Some(-1)),
            ],
        );
        fs::write(
            sidecar_path(&root.join("in").join("a.jpg").to_string_lossy()),
            "<xmp/>",
        )
        .unwrap();
        // a dry run touches nothing
        let dry = move_rejected(&c, 1, true, &Dest::default()).unwrap();
        assert_eq!((dry.candidates, dry.done), (2, 0));
        assert!(root.join("in/a.jpg").exists() && !root.join("in").join(REJECTED_DIR).exists());
        // collision: _rejected already has a.jpg
        fs::create_dir_all(root.join("in").join(REJECTED_DIR)).unwrap();
        fs::write(root.join("in").join(REJECTED_DIR).join("a.jpg"), "old").unwrap();
        let s = move_rejected(&c, 1, false, &Dest::default()).unwrap();
        assert_eq!((s.candidates, s.done, s.failed), (2, 2, 0), "{s:?}");
        assert!(!root.join("in/a.jpg").exists() && !root.join("in/d.jpg").exists());
        assert!(root.join("in/b.jpg").exists() && root.join("in/c.jpg").exists());
        assert_eq!(
            fs::read_to_string(root.join("in/_rejected/a.jpg")).unwrap(),
            "old",
            "must not overwrite"
        );
        assert_eq!(
            fs::read_to_string(root.join("in/_rejected/a (2).jpg")).unwrap(),
            "jpeg-a.jpg"
        );
        assert!(
            root.join("in/_rejected/a (2).jpg.xmp").exists(),
            "the sidecar travels with the photo"
        );
        let st: Vec<(String, String)> = c
            .prepare("SELECT status, name FROM photos ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        assert_eq!(st[0], ("moved".into(), "a (2).jpg".into()));
        assert_eq!(st[1].0, "ok");
        // the second call finds no candidates any more
        assert_eq!(
            move_rejected(&c, 1, false, &Dest::default())
                .unwrap()
                .candidates,
            0
        );
    }

    #[test]
    fn copy_picks_copies_and_is_idempotent() {
        let root = tmp("cp");
        let c = setup(
            &root,
            &[
                ("a.jpg", Some(5)),
                ("b.jpg", Some(3)),
                ("c.jpg", Some(4)),
                ("d.jpg", Some(-1)),
            ],
        );
        assert!(copy_picks(&c, 1, Some(0), false, false, &Dest::default()).is_err());
        let s = copy_picks(&c, 1, Some(4), false, false, &Dest::default()).unwrap();
        assert_eq!((s.candidates, s.done), (2, 2));
        assert!(root.join("in/_picks/a.jpg").exists() && root.join("in/_picks/c.jpg").exists());
        assert!(!root.join("in/_picks/b.jpg").exists());
        assert!(root.join("in/a.jpg").exists(), "original stays");
        let again = copy_picks(&c, 1, Some(4), false, false, &Dest::default()).unwrap();
        assert_eq!((again.done, again.skipped), (0, 2));
        assert!(!root.join("in/_picks/a (2).jpg").exists());
    }

    #[test]
    fn copy_picks_takes_picked_photos() {
        let root = tmp("picked");
        let c = setup(
            &root,
            &[
                ("star.jpg", Some(5)),
                ("pick.jpg", None),
                ("both.jpg", Some(4)),
                ("low.jpg", Some(2)),
                ("plain.jpg", None),
                ("rejected.jpg", Some(-1)),
            ],
        );
        c.execute("UPDATE photos SET pick=1 WHERE name IN ('pick.jpg', 'both.jpg', 'low.jpg', 'rejected.jpg')", [])
            .unwrap();
        let count = |min, picked| copy_picks(&c, 1, min, picked, true, &Dest::default()).unwrap().candidates;
        assert_eq!(count(Some(4), false), 2); // star, both
        assert_eq!(count(Some(4), true), 4); // + pick, low; "both" counts once
        assert_eq!(count(None, false), 0);
        let s = copy_picks(&c, 1, None, true, false, &Dest::default()).unwrap(); // picked only
        assert_eq!((s.candidates, s.done), (3, 3), "{s:?}");
        let out = root.join("in/_picks");
        assert!(out.join("pick.jpg").exists() && out.join("both.jpg").exists() && out.join("low.jpg").exists());
        assert!(!out.join("star.jpg").exists() && !out.join("plain.jpg").exists() && !out.join("rejected.jpg").exists());
    }

    #[test]
    fn missing_source_is_skipped_not_fatal() {
        let root = tmp("miss");
        let c = setup(&root, &[("a.jpg", Some(-1)), ("b.jpg", Some(-1))]);
        fs::remove_file(root.join("in/a.jpg")).unwrap();
        let s = move_rejected(&c, 1, false, &Dest::default()).unwrap();
        assert_eq!((s.done, s.skipped, s.failed), (1, 1, 0), "{s:?}");
    }

    #[test]
    fn custom_folder_name_and_parent() {
        let root = tmp("custom");
        let c = setup(&root, &[("a.jpg", Some(-1)), ("b.jpg", Some(5))]);
        let elsewhere = tmp("elsewhere");
        let d = Dest {
            parent: Some(elsewhere.to_string_lossy().into_owned()),
            name: Some("Rejects".into()),
        };
        let s = move_rejected(&c, 1, false, &d).unwrap();
        assert_eq!(s.done, 1, "{s:?}");
        assert!(elsewhere.join("Rejects").join("a.jpg").exists());
        assert!(
            !root.join("in/_rejected").exists(),
            "the default folder is not created"
        );
        let d2 = Dest {
            parent: None,
            name: Some("Selects".into()),
        };
        assert_eq!(copy_picks(&c, 1, Some(4), false, false, &d2).unwrap().done, 1);
        assert!(root.join("in/Selects/b.jpg").exists());
        assert_eq!(
            output_names(&c),
            vec!["Rejects".to_string(), "Selects".to_string()]
        );
    }

    #[test]
    fn raw_pair_travels_together_even_on_collision() {
        let root = tmp("rawpair");
        let c = setup(
            &root,
            &[("a.jpg", Some(-1)), ("b.jpg", Some(5)), ("o.orf", Some(-1))],
        );
        let inn = root.join("in");
        for f in ["a.CR3", "b.CR3", "a.CR3.xmp", "a.xmp", "a.jpg.xmp"] {
            fs::write(inn.join(f), format!("x-{f}")).unwrap();
        }
        c.execute(
            "UPDATE photos SET raw_path=?1 WHERE id=1",
            params![inn.join("a.CR3").to_string_lossy()],
        )
        .unwrap();
        c.execute(
            "UPDATE photos SET raw_path=?1 WHERE id=2",
            params![inn.join("b.CR3").to_string_lossy()],
        )
        .unwrap();
        fs::write(inn.join("o.orf.xmp"), "x").unwrap();
        // the destination folder already holds someone else's a.CR3: nothing may be overwritten
        fs::create_dir_all(inn.join(REJECTED_DIR)).unwrap();
        fs::write(inn.join(REJECTED_DIR).join("a.CR3"), "foreign").unwrap();
        let r = move_rejected(&c, 1, false, &Dest::default()).unwrap();
        assert_eq!((r.done, r.failed), (2, 0), "{:?}", r.errors);
        let rej = inn.join(REJECTED_DIR);
        assert_eq!(fs::read_to_string(rej.join("a.CR3")).unwrap(), "foreign");
        // the pair gets a shared name variant
        assert_eq!(
            fs::read_to_string(rej.join("a (2).CR3")).unwrap(),
            "x-a.CR3"
        );
        assert!(rej.join("a (2).jpg").exists());
        for f in ["a (2).CR3.xmp", "a (2).xmp", "a (2).jpg.xmp"] {
            assert!(rej.join(f).exists(), "{f}");
        }
        assert!(!inn.join("a.CR3").exists() && !inn.join("a.xmp").exists());
        // a RAW without JPG is moved together with its sidecars too
        assert!(rej.join("o.orf").exists() && rej.join("o.orf.xmp").exists());
        // rating 5 stays, together with the RAW
        assert!(inn.join("b.jpg").exists() && inn.join("b.CR3").exists());
        let (p, rp): (String, Option<String>) = c
            .query_row("SELECT path, raw_path FROM photos WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert!(p.ends_with("a (2).jpg") && rp.unwrap().ends_with("a (2).CR3"));
        // copying the best takes the RAW too
        let d = Dest {
            parent: None,
            name: Some("Chosen".into()),
        };
        assert_eq!(copy_picks(&c, 1, Some(4), false, false, &d).unwrap().done, 1);
        assert!(inn.join("Chosen/b.jpg").exists() && inn.join("Chosen/b.CR3").exists());
        assert!(inn.join("b.CR3").exists(), "original stays");
    }

    #[test]
    fn bad_names_are_rejected() {
        for n in [
            "", " ", ".", "..", "a/b", "a\\b", "x:y", "what?", "dot.", "a|b",
        ] {
            assert!(n.trim().is_empty() || !valid_name(n), "{n:?}");
        }
        assert!(valid_name("Rejected 2024") && valid_name("_ok"));
        let root = tmp("badname");
        let c = setup(&root, &[("a.jpg", Some(-1))]);
        let d = Dest {
            parent: None,
            name: Some("../escape".into()),
        };
        assert!(move_rejected(&c, 1, false, &d).is_err());
        let rel = Dest {
            parent: Some("relative".into()),
            name: None,
        };
        assert!(move_rejected(&c, 1, false, &rel).is_err());
        assert!(root.join("in/a.jpg").exists());
    }

    #[test]
    fn output_dirs_are_recognized() {
        assert!(
            is_output_dir("_rejected") && is_output_dir("_PICKS") && !is_output_dir("rejected")
        );
    }
}
