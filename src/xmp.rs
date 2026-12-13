//! Ratings and colour labels in sidecar files `<name>.<extension>.xmp` next to the original
//! (`xmp:Rating`, -1 = rejected; `xmp:Label`: Red, Yellow, Green, Blue, Purple).
//! Original photos are never modified. An existing XMP file (e.g. from darktable or Lightroom) is preserved:
//! only these two properties change. If we do not understand the structure, the file is left untouched
//! and an error is returned. The same files are read when a photo is first seen (`read_marks`), so ratings
//! made in another program, or before the database was deleted, show up in the grid.
use rusqlite::{params, Connection};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

/// Colour labels understood by Lightroom, Bridge and darktable (Adobe's default names).
pub const LABELS: [&str; 5] = ["Red", "Yellow", "Green", "Blue", "Purple"];

/// The canonical spelling of a label, or None when it is not one of `LABELS`.
pub fn normalize_label(s: &str) -> Option<&'static str> {
    LABELS.iter().copied().find(|l| l.eq_ignore_ascii_case(s.trim()))
}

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
    if raw.is_some() || crate::raw::is_raw(Path::new(photo)) {
        v.push(Path::new(photo).with_extension("xmp"));
    }
    v
}

fn new_xmp(rating: i64, label: Option<&str>) -> String {
    let label = label
        .map(|l| format!(" xmp:Label=\"{l}\""))
        .unwrap_or_default();
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
  <rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"{rating}\"{label}/>\n\
 </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>\n"
    )
}

/// Attribute `name="v"` or `name='v'` preceded by whitespace (so `xmp:Rating` does not match inside
/// `MicrosoftPhoto:Rating` or `xmp:RatingX`). Returns (start of the leading whitespace, value start, value end,
/// end after the closing quote).
fn find_attr(s: &str, name: &str) -> Option<(usize, usize, usize, usize)> {
    let mut from = 0;
    while let Some(rel) = s[from..].find(name) {
        let i = from + rel;
        from = i + name.len();
        let before_ok = s[..i].chars().next_back().is_some_and(char::is_whitespace);
        let rest = &s[i + name.len()..];
        let eq = rest.len() - rest.trim_start().len();
        let rest2 = rest.trim_start();
        if !before_ok || !rest2.starts_with('=') {
            continue;
        }
        let after_eq = &rest2[1..];
        let ws2 = after_eq.len() - after_eq.trim_start().len();
        let q = after_eq.trim_start().chars().next()?;
        if q != '"' && q != '\'' {
            continue;
        }
        let vstart = i + name.len() + eq + 1 + ws2 + 1;
        let vend = vstart + s[vstart..].find(q)?;
        let ws_start = s[..i].trim_end().len();
        return Some((ws_start, vstart, vend, vend + 1));
    }
    None
}

/// Element `<name>v</name>`. Returns (element start, value start, value end, element end).
fn find_elem(s: &str, name: &str) -> Option<(usize, usize, usize, usize)> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let i = s.find(&open)?;
    let vstart = i + open.len();
    let vend = vstart + s[vstart..].find(&close)?;
    Some((i, vstart, vend, vend + close.len()))
}

/// The value of an XMP simple property in attribute or element form.
pub fn read_prop(s: &str, name: &str) -> Option<String> {
    find_attr(s, name)
        .or_else(|| find_elem(s, name))
        .map(|(_, a, b, _)| s[a..b].trim().to_string())
}

/// Sets (`Some`) or removes (`None`) a simple property in the `xmp` namespace. Returns the new content,
/// or Err when the file cannot be changed safely (no `rdf:Description` to put it in).
pub fn set_prop(existing: &str, name: &str, value: Option<&str>) -> Result<String, String> {
    if let Some((ws, a, b, end)) = find_attr(existing, name) {
        return Ok(match value {
            Some(v) => format!("{}{}{}", &existing[..a], v, &existing[b..]),
            None => format!("{}{}", &existing[..ws], &existing[end..]),
        });
    }
    if let Some((start, a, b, end)) = find_elem(existing, name) {
        return Ok(match value {
            Some(v) => format!("{}{}{}", &existing[..a], v, &existing[b..]),
            None => format!("{}{}", &existing[..start], &existing[end..]),
        });
    }
    // an element form we do not understand (attributes such as rdf:datatype, self-closing, nested):
    // adding an attribute would duplicate the property, so the file is left as it is
    let open = format!("<{name}");
    if existing.match_indices(&open).any(|(i, _)| {
        existing[i + open.len()..].starts_with(|c: char| c.is_whitespace() || c == '/')
    }) {
        return Err(format!("unrecognised {name} element"));
    }
    let Some(value) = value else {
        return Ok(existing.to_string()); // nothing to remove
    };
    // add the attribute to the first rdf:Description; the xmp namespace is declared when missing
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
    let insert_at = d + "<rdf:Description".len();
    Ok(format!(
        "{}{} {}=\"{}\"{}",
        &existing[..insert_at],
        ns,
        name,
        value,
        &existing[insert_at..]
    ))
}

/// Returns the new XMP content with the rating set, or Err when the file cannot be changed safely.
#[cfg(test)]
pub fn set_rating(existing: &str, rating: i64) -> Result<String, String> {
    set_prop(existing, "xmp:Rating", Some(&rating.to_string()))
}

/// Which marks changed. Only those are written into an existing sidecar, so a value we did not change
/// (a rating made in another program, a custom Lightroom label such as "Select") is never overwritten.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fields {
    pub rating: bool,
    pub label: bool,
}

impl Fields {
    #[cfg(test)]
    pub const ALL: Fields = Fields { rating: true, label: true };

    pub fn any(self) -> bool {
        self.rating || self.label
    }

    pub fn merge(self, o: Fields) -> Fields {
        Fields { rating: self.rating || o.rating, label: self.label || o.label }
    }
}

/// Writes the changed marks (`fields`) to every sidecar of the photo.
pub fn write_marks(
    photo: &str,
    raw: Option<&str>,
    rating: Option<i64>,
    label: Option<&str>,
    fields: Fields,
) -> Result<(), String> {
    if !fields.any() {
        return Ok(());
    }
    let mut errs = Vec::new();
    for path in sidecars(photo, raw) {
        if let Err(e) = write_marks_to(&path, rating, label, fields) {
            errs.push(format!("{}: {e}", path.display()));
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("; "))
    }
}

fn write_marks_to(path: &Path, rating: Option<i64>, label: Option<&str>, fields: Fields) -> Result<(), String> {
    let r = rating.unwrap_or(0);
    let content = match std::fs::read_to_string(path) {
        Ok(old) => {
            let mut s = old.clone();
            if fields.rating {
                s = set_prop(&s, "xmp:Rating", Some(&r.to_string()))?;
            }
            if fields.label {
                // removing: only a label of ours goes; another program's own label (e.g. "Select") stays
                let ours = read_prop(&s, "xmp:Label").is_none_or(|v| normalize_label(&v).is_some());
                if label.is_some() || ours {
                    s = set_prop(&s, "xmp:Label", label)?;
                }
            }
            if s == old {
                return Ok(()); // nothing changed: leave the file (and its date) alone
            }
            s
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if rating.is_none() && label.is_none() {
                return Ok(()); // nothing to write
            }
            new_xmp(r, label) // a new file holds the full current state
        }
        Err(e) => return Err(e.to_string()),
    };
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    // written and synced before the rename: a power cut must not leave an empty sidecar in place of another program's file
    (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()
    })()
    .map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Rating and label found in existing sidecars (the first sidecar holding a value wins, in `sidecars` order).
/// Rating 0 means "no rating"; values outside -1..=5 and unknown labels are ignored.
#[derive(Debug, Default, PartialEq)]
pub struct Marks {
    pub rating: Option<i64>,
    pub label: Option<&'static str>,
}

pub fn read_marks(photo: &str, raw: Option<&str>) -> Marks {
    let mut m = Marks::default();
    for path in sidecars(photo, raw) {
        let Ok(s) = std::fs::read_to_string(&path) else {
            continue;
        };
        if m.rating.is_none() {
            m.rating = read_prop(&s, "xmp:Rating")
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| v.round() as i64)
                .filter(|v| (-1..=5).contains(v) && *v != 0);
        }
        if m.label.is_none() {
            m.label = read_prop(&s, "xmp:Label").and_then(|v| normalize_label(&v));
        }
        if m.rating.is_some() && m.label.is_some() {
            break;
        }
    }
    m
}

static SENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static DONE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The queue of the sidecar writer. Counts what was queued so that `flush` can wait for it.
#[derive(Clone)]
pub struct XmpTx(mpsc::Sender<(i64, Fields)>);

impl XmpTx {
    pub fn send(&self, m: (i64, Fields)) -> Result<(), mpsc::SendError<(i64, Fields)>> {
        SENT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.0.send(m)
    }
}

/// Waits (at most `max`) until every queued sidecar write is on disk. Called when the window closes: the writer
/// waits 1 s for more changes, and the process must not end before it has written them.
pub fn flush(max: Duration) {
    let end = std::time::Instant::now() + max;
    while DONE.load(std::sync::atomic::Ordering::SeqCst) < SENT.load(std::sync::atomic::Ordering::SeqCst) && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Background thread: collects photo ids and, after 1 s of quiet, writes the current marks from the database.
pub fn spawn_writer(db: Arc<Mutex<Connection>>) -> XmpTx {
    let (tx, rx) = mpsc::channel::<(i64, Fields)>();
    std::thread::spawn(move || {
        let mut pending: HashMap<i64, Fields> = HashMap::new();
        let mut received = 0usize;
        loop {
            let got = if pending.is_empty() {
                rx.recv().map_err(|_| ())
            } else {
                rx.recv_timeout(Duration::from_secs(1)).map_err(|_| ())
            };
            match got {
                Ok((id, f)) => {
                    received += 1;
                    let e = pending.entry(id).or_default();
                    *e = e.merge(f);
                    continue;
                }
                Err(()) if pending.is_empty() => return, // channel closed
                Err(()) => {}
            }
            for (id, fields) in pending.drain().collect::<Vec<_>>() {
                type Row = (String, Option<String>, Option<i64>, Option<String>);
                let row: Option<Row> = {
                    let c = db.lock().unwrap();
                    c.query_row(
                        "SELECT path, raw_path, rating, label FROM photos WHERE id=?1 AND status='ok'",
                        params![id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .ok()
                };
                if let Some((path, raw, rating, label)) = row {
                    let label = label.as_deref().and_then(normalize_label);
                    if let Err(e) = write_marks(&path, raw.as_deref(), rating, label, fields) {
                        eprintln!("XMP {path}: {e}");
                    }
                }
            }
            DONE.store(received, std::sync::atomic::Ordering::SeqCst);
        }
    });
    XmpTx(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_file_has_rating() {
        let x = new_xmp(4, None);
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
    fn single_quotes_and_name_boundaries() {
        // a single-quoted attribute is replaced, not duplicated
        let src = "<rdf:Description xmp:Rating='2'/>";
        assert_eq!(set_rating(src, 4).unwrap(), "<rdf:Description xmp:Rating='4'/>");
        // MicrosoftPhoto:Rating is a different property and stays untouched
        let src = "<rdf:Description xmlns:xmp=\"x\" MicrosoftPhoto:Rating=\"75\"/>";
        let out = set_rating(src, 3).unwrap();
        assert!(out.contains("MicrosoftPhoto:Rating=\"75\"") && out.contains(" xmp:Rating=\"3\""));
        assert_eq!(read_prop(src, "xmp:Rating"), None);
    }

    #[test]
    fn label_set_replace_remove() {
        let x = new_xmp(0, Some("Red"));
        assert_eq!(read_prop(&x, "xmp:Label").as_deref(), Some("Red"));
        let y = set_prop(&x, "xmp:Label", Some("Blue")).unwrap();
        assert_eq!(read_prop(&y, "xmp:Label").as_deref(), Some("Blue"));
        let z = set_prop(&y, "xmp:Label", None).unwrap();
        assert_eq!(read_prop(&z, "xmp:Label"), None);
        assert!(z.contains("xmp:Rating=\"0\"/>")); // removal leaves no stray space or quote
        // element form is removed whole
        let e = "<rdf:Description><xmp:Label>Green</xmp:Label><xmp:Rating>2</xmp:Rating></rdf:Description>";
        assert_eq!(
            set_prop(e, "xmp:Label", None).unwrap(),
            "<rdf:Description><xmp:Rating>2</xmp:Rating></rdf:Description>"
        );
        // removing something absent changes nothing, even in an unknown structure
        assert_eq!(set_prop("<html/>", "xmp:Label", None).unwrap(), "<html/>");
    }

    #[test]
    fn label_names_normalised() {
        assert_eq!(normalize_label("red"), Some("Red"));
        assert_eq!(normalize_label(" PURPLE "), Some("Purple"));
        assert_eq!(normalize_label("Select"), None); // renamed label sets are not imported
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
        write_marks(&j, Some(&r), Some(5), Some("Green"), Fields::ALL).unwrap();
        for f in ["P1.jpg.xmp", "P1.ARW.xmp", "P1.xmp"] {
            let s = std::fs::read_to_string(dir.join(f)).unwrap();
            assert!(s.contains("xmp:Rating=\"5\"") && s.contains("xmp:Label=\"Green\""), "{f}");
        }
        assert_eq!(
            read_marks(&j, Some(&r)),
            Marks { rating: Some(5), label: Some("Green") }
        );
        write_marks(&j, Some(&r), Some(-1), None, Fields::ALL).unwrap();
        let s = std::fs::read_to_string(dir.join("P1.xmp")).unwrap();
        assert!(s.contains("xmp:Rating=\"-1\"") && !s.contains("xmp:Label"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_roundtrip_and_clear() {
        let dir = std::env::temp_dir().join(format!("restcull_xmp_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("A1.JPG").to_string_lossy().into_owned();
        write_marks(&photo, None, Some(4), None, Fields::ALL).unwrap();
        assert!(std::fs::read_to_string(sidecar_path(&photo))
            .unwrap()
            .contains("xmp:Rating=\"4\""));
        write_marks(&photo, None, Some(-1), None, Fields::ALL).unwrap();
        assert!(std::fs::read_to_string(sidecar_path(&photo))
            .unwrap()
            .contains("xmp:Rating=\"-1\""));
        write_marks(&photo, None, None, None, Fields::ALL).unwrap();
        assert!(std::fs::read_to_string(sidecar_path(&photo))
            .unwrap()
            .contains("xmp:Rating=\"0\""));
        // rating 0 reads back as "no rating"
        assert_eq!(read_marks(&photo, None), Marks::default());
        // no file + no rating = nothing is created
        let other = dir.join("B2.JPG").to_string_lossy().into_owned();
        write_marks(&other, None, None, None, Fields::ALL).unwrap();
        assert!(!sidecar_path(&other).exists());
        // a label alone creates the file
        write_marks(&other, None, None, Some("Yellow"), Fields::ALL).unwrap();
        assert_eq!(read_marks(&other, None).label, Some("Yellow"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reads_lightroom_style_files() {
        // Lightroom writes element-free attributes with a namespace prefix on the Description
        let lr = "<x:xmpmeta><rdf:RDF><rdf:Description rdf:about=\"\"\n    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n    xmp:Rating=\"3\"\n    xmp:Label=\"Purple\">\n</rdf:Description></rdf:RDF></x:xmpmeta>";
        assert_eq!(read_prop(lr, "xmp:Rating").as_deref(), Some("3"));
        assert_eq!(read_prop(lr, "xmp:Label").as_deref(), Some("Purple"));
        let out = set_prop(lr, "xmp:Label", None).unwrap();
        assert!(out.contains("xmp:Rating=\"3\">") && !out.contains("Label"));
    }

    #[test]
    fn unknown_element_form_is_not_duplicated() {
        let typed = "<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n <xmp:Rating rdf:datatype=\"int\">4</xmp:Rating>\n</rdf:Description>";
        assert!(set_prop(typed, "xmp:Rating", Some("2")).is_err());
        assert!(set_prop(typed, "xmp:Rating", None).is_err());
        // a different property with the same prefix is not mistaken for it
        let other = "<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n <xmp:RatingPercent>80</xmp:RatingPercent>\n</rdf:Description>";
        assert!(set_prop(other, "xmp:Rating", Some("2")).unwrap().contains("xmp:Rating=\"2\""));
    }

    #[test]
    fn writes_only_the_changed_marks() {
        let dir = std::env::temp_dir().join(format!("restcull_xmp_fields_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("C3.JPG").to_string_lossy().into_owned();
        let side = sidecar_path(&photo);
        // made in Lightroom: 4 stars and a custom label we do not know
        let lr = "<x:xmpmeta><rdf:RDF><rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"4\" xmp:Label=\"Select\"/></rdf:RDF></x:xmpmeta>";
        std::fs::write(&side, lr).unwrap();
        // the database knows neither (photo seen before the sidecar was made): a label-less change of the
        // label field must not touch the rating nor remove the foreign label
        write_marks(&photo, None, None, None, Fields { rating: false, label: true }).unwrap();
        assert_eq!(std::fs::read_to_string(&side).unwrap(), lr);
        // nothing changed at all (a pick): the file is not touched
        write_marks(&photo, None, None, None, Fields::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&side).unwrap(), lr);
        // a rating change keeps the foreign label
        write_marks(&photo, None, Some(2), None, Fields { rating: true, label: false }).unwrap();
        let s = std::fs::read_to_string(&side).unwrap();
        assert!(s.contains("xmp:Rating=\"2\"") && s.contains("xmp:Label=\"Select\""), "{s}");
        // setting one of our labels replaces it; removing it then removes ours
        write_marks(&photo, None, Some(2), Some("Blue"), Fields { rating: false, label: true }).unwrap();
        assert!(std::fs::read_to_string(&side).unwrap().contains("xmp:Label=\"Blue\""));
        write_marks(&photo, None, Some(2), None, Fields { rating: false, label: true }).unwrap();
        let s = std::fs::read_to_string(&side).unwrap();
        assert!(s.contains("xmp:Rating=\"2\"") && !s.contains("Label"), "{s}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
