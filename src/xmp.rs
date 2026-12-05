//! Writing ratings to sidecar files `<name>.<extension>.xmp` next to the original (`xmp:Rating`, -1 = rejected).
//! Original JPGs are never modified. An existing XMP file (e.g. from darktable) is preserved:
//! only the rating is replaced. If we do not understand the structure, the file is left untouched and an error is returned.
use rusqlite::{params, Connection};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

pub fn sidecar_path(photo: &str) -> PathBuf {
    PathBuf::from(format!("{photo}.xmp"))
}

/// All sidecars of one photo, always in the same order (export maps old to new by index):
/// `<file>.xmp` (darktable, digiKam), `<raw>.xmp` for a paired RAW and `<name>.xmp` (Lightroom, Bridge,
/// Capture One) only when a RAW is involved.
pub fn sidecars(photo: &str, raw: Option<&str>) -> Vec<PathBuf> {
    let mut v = vec![sidecar_path(photo)];
    if let Some(r) = raw {
        v.push(sidecar_path(r));
    }
    if raw.is_some() || crate::raw::is_raw(std::path::Path::new(photo)) {
        v.push(std::path::Path::new(photo).with_extension("xmp"));
    }
    v
}

fn new_xmp(rating: i64) -> String {
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
  <rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"{rating}\"/>\n\
 </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>\n"
    )
}

/// Returns the new XMP content with the rating set, or Err when the file cannot be changed safely.
pub fn set_rating(existing: &str, rating: i64) -> Result<String, String> {
    let value = rating.to_string();
    // 1) attribute xmp:Rating="..."
    if let Some(i) = existing.find("xmp:Rating=\"") {
        let start = i + "xmp:Rating=\"".len();
        let end = existing[start..]
            .find('"')
            .ok_or("malformed xmp:Rating attribute")?
            + start;
        return Ok(format!(
            "{}{}{}",
            &existing[..start],
            value,
            &existing[end..]
        ));
    }
    // 2) element <xmp:Rating>...</xmp:Rating>
    if let Some(i) = existing.find("<xmp:Rating>") {
        let start = i + "<xmp:Rating>".len();
        let end = existing[start..]
            .find("</xmp:Rating>")
            .ok_or("malformed xmp:Rating element")?
            + start;
        return Ok(format!(
            "{}{}{}",
            &existing[..start],
            value,
            &existing[end..]
        ));
    }
    // 3) add the attribute to the first rdf:Description; we require the xmp namespace declaration
    let d = existing
        .find("<rdf:Description")
        .ok_or("no rdf:Description")?;
    let tag_end = existing[d..].find('>').ok_or("malformed rdf:Description")? + d;
    let head = &existing[d..tag_end];
    let ns = if head.contains("xmlns:xmp=") {
        ""
    } else {
        " xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\""
    };
    // insert right after the tag name, before a possible "/" or ">"
    let insert_at = d + "<rdf:Description".len();
    Ok(format!(
        "{}{} xmp:Rating=\"{}\"{}",
        &existing[..insert_at],
        ns,
        value,
        &existing[insert_at..]
    ))
}

pub fn write_rating(photo: &str, raw: Option<&str>, rating: Option<i64>) -> Result<(), String> {
    let mut errs = Vec::new();
    for path in sidecars(photo, raw) {
        if let Err(e) = write_rating_to(&path, rating) {
            errs.push(format!("{}: {e}", path.display()));
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("; "))
    }
}

fn write_rating_to(path: &std::path::Path, rating: Option<i64>) -> Result<(), String> {
    let r = rating.unwrap_or(0);
    let content = match std::fs::read_to_string(path) {
        Ok(s) => set_rating(&s, r)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if rating.is_none() {
                return Ok(()); // nothing to clear
            }
            new_xmp(r)
        }
        Err(e) => return Err(e.to_string()),
    };
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    std::fs::write(&tmp, content).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Background thread: collects photo ids and, after 1 s of quiet, writes the current ratings from the database.
pub fn spawn_writer(db: Arc<Mutex<Connection>>) -> mpsc::Sender<i64> {
    let (tx, rx) = mpsc::channel::<i64>();
    std::thread::spawn(move || {
        let mut pending: HashSet<i64> = HashSet::new();
        loop {
            let got = if pending.is_empty() {
                rx.recv().map_err(|_| ())
            } else {
                rx.recv_timeout(Duration::from_secs(1))
                    .map_err(|e| match e {
                        mpsc::RecvTimeoutError::Timeout => (),
                        mpsc::RecvTimeoutError::Disconnected => (),
                    })
            };
            match got {
                Ok(id) => {
                    pending.insert(id);
                    continue;
                }
                Err(()) if pending.is_empty() => return, // channel closed
                Err(()) => {}
            }
            for id in pending.drain().collect::<Vec<_>>() {
                let row: Option<(String, Option<String>, Option<i64>)> = {
                    let c = db.lock().unwrap();
                    c.query_row(
                        "SELECT path, raw_path, rating FROM photos WHERE id=?1 AND status='ok'",
                        params![id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .ok()
                };
                if let Some((path, raw, rating)) = row {
                    if let Err(e) = write_rating(&path, raw.as_deref(), rating) {
                        eprintln!("XMP {path}: {e}");
                    }
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_file_has_rating() {
        let x = new_xmp(4);
        assert!(x.contains("xmp:Rating=\"4\""));
        assert_eq!(
            set_rating(&x, -1)
                .unwrap()
                .matches("xmp:Rating=\"-1\"")
                .count(),
            1
        );
    }

    #[test]
    fn replaces_attribute_keeps_rest() {
        let src = "<rdf:Description a=\"1\" xmp:Rating=\"2\" darktable:history=\"keep\"/>";
        let out = set_rating(src, 5).unwrap();
        assert_eq!(
            out,
            "<rdf:Description a=\"1\" xmp:Rating=\"5\" darktable:history=\"keep\"/>"
        );
    }

    #[test]
    fn replaces_element_form() {
        let src = "<rdf:Description><xmp:Rating>3</xmp:Rating></rdf:Description>";
        assert_eq!(
            set_rating(src, 1).unwrap(),
            "<rdf:Description><xmp:Rating>1</xmp:Rating></rdf:Description>"
        );
    }

    #[test]
    fn adds_attribute_to_foreign_xmp() {
        let src = "<rdf:Description rdf:about=\"\" xmlns:dc=\"x\">\n</rdf:Description>";
        let out = set_rating(src, 3).unwrap();
        assert!(
            out.contains("xmp:Rating=\"3\"")
                && out.contains("xmlns:xmp=")
                && out.contains("xmlns:dc=\"x\"")
        );
        // the result can be modified again
        assert!(set_rating(&out, 2).unwrap().contains("xmp:Rating=\"2\""));
    }

    #[test]
    fn refuses_unknown_structure() {
        assert!(set_rating("<html>nope</html>", 3).is_err());
    }

    #[test]
    fn sidecar_sets() {
        assert_eq!(
            sidecars("d/a.jpg", None),
            vec![PathBuf::from("d/a.jpg.xmp")]
        );
        assert_eq!(
            sidecars("d/a.jpg", Some("d/a.CR3")),
            vec![
                PathBuf::from("d/a.jpg.xmp"),
                PathBuf::from("d/a.CR3.xmp"),
                PathBuf::from("d/a.xmp")
            ]
        );
        assert_eq!(
            sidecars("d/b.ORF", None),
            vec![PathBuf::from("d/b.ORF.xmp"), PathBuf::from("d/b.xmp")]
        );
    }

    #[test]
    fn raw_pair_gets_all_sidecars_and_rating_roundtrips() {
        let dir = std::env::temp_dir().join(format!("restcull_xmp_raw_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (j, r) = (
            dir.join("P1.jpg").to_string_lossy().into_owned(),
            dir.join("P1.ARW").to_string_lossy().into_owned(),
        );
        write_rating(&j, Some(&r), Some(5)).unwrap();
        for f in ["P1.jpg.xmp", "P1.ARW.xmp", "P1.xmp"] {
            assert!(
                std::fs::read_to_string(dir.join(f))
                    .unwrap()
                    .contains("xmp:Rating=\"5\""),
                "{f}"
            );
        }
        write_rating(&j, Some(&r), Some(-1)).unwrap();
        assert!(std::fs::read_to_string(dir.join("P1.xmp"))
            .unwrap()
            .contains("xmp:Rating=\"-1\""));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_roundtrip_and_clear() {
        let dir = std::env::temp_dir().join(format!("restcull_xmp_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("A1.JPG").to_string_lossy().into_owned();
        write_rating(&photo, None, Some(4)).unwrap();
        assert!(std::fs::read_to_string(sidecar_path(&photo))
            .unwrap()
            .contains("xmp:Rating=\"4\""));
        write_rating(&photo, None, Some(-1)).unwrap();
        assert!(std::fs::read_to_string(sidecar_path(&photo))
            .unwrap()
            .contains("xmp:Rating=\"-1\""));
        write_rating(&photo, None, None).unwrap();
        assert!(std::fs::read_to_string(sidecar_path(&photo))
            .unwrap()
            .contains("xmp:Rating=\"0\""));
        // no file + no rating = nothing is created
        let other = dir.join("B2.JPG").to_string_lossy().into_owned();
        write_rating(&other, None, None).unwrap();
        assert!(!sidecar_path(&other).exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
