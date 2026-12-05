//! Folder watching: new, changed or removed JPG and RAW files trigger a rescan after a quiet moment.
//! The scan is idempotent (nothing is recomputed for unchanged files), so events can be coalesced.

use crate::server::{start_scan, AppState};
use notify::{EventKind, RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

/// Quiet time after the last event before a scan starts (copying a big series takes a while and produces an avalanche of events).
const QUIET: Duration = Duration::from_secs(3);

pub fn is_jpeg_event(p: &Path) -> bool {
    crate::raw::is_photo(p)
}

fn relevant(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
    )
}

/// The longest watched root that contains the event path.
fn root_of<'a>(roots: &'a [PathBuf], p: &Path) -> Option<&'a PathBuf> {
    roots
        .iter()
        .filter(|r| p.starts_with(r))
        .max_by_key(|r| r.as_os_str().len())
}

pub fn spawn(state: &AppState) {
    let (tx, rx) = mpsc::channel::<PathBuf>();
    *state.watch_tx.lock().unwrap() = Some(tx);
    let st = state.clone();
    // folders known from previous runs
    let known: Vec<PathBuf> = {
        let c = st.db.lock().unwrap();
        let mut q = match c.prepare("SELECT path FROM dirs") {
            Ok(q) => q,
            Err(_) => return,
        };
        q.query_map([], |r| r.get::<_, String>(0))
            .map(|it| it.flatten().map(PathBuf::from).collect())
            .unwrap_or_default()
    };
    std::thread::spawn(move || {
        let (ev_tx, ev_rx) = mpsc::channel::<notify::Result<notify::Event>>();
        let mut w = match notify::recommended_watcher(move |e| {
            let _ = ev_tx.send(e);
        }) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("folder watcher disabled: {e}");
                return;
            }
        };
        let mut roots: Vec<PathBuf> = Vec::new();
        let add = |w: &mut notify::RecommendedWatcher, roots: &mut Vec<PathBuf>, p: PathBuf| {
            if !roots.contains(&p) && p.is_dir() && w.watch(&p, RecursiveMode::Recursive).is_ok() {
                roots.push(p);
            }
        };
        for p in known {
            add(&mut w, &mut roots, p);
        }
        let mut dirty: HashMap<PathBuf, Instant> = HashMap::new();
        loop {
            while let Ok(p) = rx.try_recv() {
                add(&mut w, &mut roots, p);
            }
            match ev_rx.recv_timeout(Duration::from_millis(500)) {
                Ok(Ok(ev)) if relevant(&ev.kind) => {
                    for p in ev.paths.iter().filter(|p| is_jpeg_event(p)) {
                        if let Some(r) = root_of(&roots, p) {
                            dirty.insert(r.clone(), Instant::now());
                        }
                    }
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            let due: Vec<PathBuf> = dirty
                .iter()
                .filter(|(_, t)| t.elapsed() >= QUIET)
                .map(|(p, _)| p.clone())
                .collect();
            for r in due {
                // scan in progress: try again next round (the events are already remembered)
                if start_scan(&st, r.clone()).is_ok() || !r.is_dir() {
                    dirty.remove(&r);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_jpeg_events_count() {
        assert!(is_jpeg_event(Path::new("a/B.JPG")));
        assert!(is_jpeg_event(Path::new("a/b.jpeg")));
        assert!(!is_jpeg_event(Path::new("a/b.jpg.xmp")));
        assert!(!is_jpeg_event(Path::new("a/b.png")));
        assert!(is_jpeg_event(Path::new("a/b.CR3")) && is_jpeg_event(Path::new("a/b.arw")));
        assert!(!is_jpeg_event(Path::new("a/b.ARW.xmp")) && !is_jpeg_event(Path::new("a/b.xmp")));
    }

    #[test]
    fn nested_root_wins() {
        let roots = vec![PathBuf::from("C:/a"), PathBuf::from("C:/a/b")];
        assert_eq!(
            root_of(&roots, Path::new("C:/a/b/x.jpg")),
            Some(&PathBuf::from("C:/a/b"))
        );
        assert_eq!(root_of(&roots, Path::new("C:/z/x.jpg")), None);
    }
}
