mod bundle;
mod db;
mod export;
mod learn;
mod rank;
mod raw;
mod scan;
mod series;
mod server;
mod thumbs;
mod watcher;
mod worker;
mod xmp;

use scan::Progress;
use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc, Mutex},
};
use tokio::sync::broadcast;

fn arg(name: &str) -> Option<String> {
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == name {
            return it.next();
        }
    }
    None
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Is Restcull already serving on this port (does it answer /api/state)? Then a second launch just opens the browser.
fn restcull_already_running(port: u16) -> bool {
    use std::io::{Read, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) =
        std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(800))
    else {
        return false;
    };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
    let req = format!("GET /api/state HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    let _ = s.take(4096).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).contains("\"dirs\"")
}

fn default_db() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    // keep using data from before the rename (Culler) until a database exists under the new name
    let (old, new) = (
        base.join("Culler").join("culler.db"),
        base.join("Restcull").join("restcull.db"),
    );
    if !new.exists() && old.exists() {
        old
    } else {
        new
    }
}

#[tokio::main]
async fn main() {
    let port: u16 = arg("--port").and_then(|p| p.parse().ok()).unwrap_or(47831);
    let db_path = arg("--db").map(PathBuf::from).unwrap_or_else(default_db);
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).expect("cannot create the database folder");
    }
    let no_browser = std::env::args().any(|a| a == "--no-browser");
    // single-file build: worker scripts, models and uv are inside the exe; extract them when there is no worker directory of our own
    if bundle::has_embedded_worker() && worker::find_unprepared(arg("--worker-dir")).is_none() {
        let runtime = std::path::absolute(db_path.parent().unwrap())
            .unwrap_or_else(|_| db_path.parent().unwrap().to_path_buf())
            .join("runtime");
        match bundle::extract(&runtime) {
            Ok(0) => {}
            Ok(n) => println!("Extracted {n} support files to {}", runtime.display()),
            Err(e) => eprintln!("Could not extract support files: {e}"),
        }
    }
    let procs: usize = arg("--procs").and_then(|p| p.parse().ok()).unwrap_or(6);
    let cache = arg("--cache")
        .map(PathBuf::from)
        .unwrap_or_else(|| db_path.parent().unwrap().join("cache"));
    std::fs::create_dir_all(&cache).expect("cannot create the cache folder");
    let conn = db::open(&db_path).expect("cannot open the database");
    let (tx, _rx) = broadcast::channel::<Progress>(256);
    let db = Arc::new(Mutex::new(conn));
    let xmp_tx = xmp::spawn_writer(db.clone());
    let cache_for_setup = cache.clone();
    let state = server::AppState {
        db,
        xmp_tx,
        tx,
        last: Arc::new(Mutex::new(Progress {
            phase: "idle".into(),
            ..Default::default()
        })),
        scanning: Arc::new(AtomicBool::new(false)),
        watch_tx: Arc::new(Mutex::new(None)),
        port,
        worker: Arc::new(Mutex::new(worker::find_config(
            arg("--worker-dir"),
            &cache,
            procs,
        ))),
        setup: Arc::new(Mutex::new(String::new())),
        cache,
    };
    watcher::spawn(&state);
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) => {
            if restcull_already_running(port) {
                println!(
                    "Restcull is already running at http://127.0.0.1:{port}: opening it in the browser."
                );
                if !no_browser {
                    open_browser(&format!("http://127.0.0.1:{port}"));
                }
                return;
            }
            eprintln!("Port {port} is in use by another program or unavailable ({e}). Start with another port, e.g. Restcull.exe --port 47832");
            std::process::exit(1);
        }
    };
    let ready = state.worker.lock().unwrap().clone();
    match &ready {
        Some(w) => {
            println!("Analysis worker: {} processes ({})", w.procs, w.script.display());
            // environment older than requirements.lock (e.g. RAW support arrived with an exe update): top it up in the background
            if !worker::env_in_sync(w) {
                if let Some(uv) = worker::find_uv() {
                    let (w, setup) = (w.clone(), state.setup.clone());
                    std::thread::spawn(move || {
                        *setup.lock().unwrap() = "Updating the analysis environment (a moment, needs internet)…".into();
                        match worker::sync_env(&w, &uv) {
                            Ok(()) => println!("Analysis environment updated"),
                            Err(e) => eprintln!("Could not update the analysis environment: {e}"),
                        }
                        setup.lock().unwrap().clear();
                    });
                }
            }
        }
        None => match (worker::find_unprepared(arg("--worker-dir")), worker::find_uv()) {
            (Some(dir), Some(uv)) => {
                println!("First run: preparing the face analysis environment in the background ({})", dir.display());
                *state.setup.lock().unwrap() = "First run: preparing face analysis (a few minutes, needs internet)…".into();
                let (w, setup, cache2) = (state.worker.clone(), state.setup.clone(), cache_for_setup.clone());
                let dir_arg = dir.to_string_lossy().into_owned();
                std::thread::spawn(move || match worker::bootstrap_venv(&dir, &uv) {
                    Ok(()) => {
                        *w.lock().unwrap() = worker::find_config(Some(dir_arg), &cache2, procs);
                        setup.lock().unwrap().clear();
                        println!("Analysis environment ready");
                    }
                    Err(e) => {
                        eprintln!("Could not prepare face analysis: {e}");
                        *setup.lock().unwrap() = format!("Face analysis unavailable: {e}");
                    }
                });
            }
            _ => println!("WARNING: worker not found (a worker directory with analyze.py and .venv, or uv): face analysis disabled"),
        },
    }
    println!(
        "Restcull: http://127.0.0.1:{port}  (database: {})",
        db_path.display()
    );
    println!("This window is the server. Close it to quit the program.");
    if !no_browser {
        open_browser(&format!("http://127.0.0.1:{port}"));
    }
    axum::serve(listener, server::router(state))
        .await
        .expect("server stopped");
}
