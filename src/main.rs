// A release build with the native window is a GUI program: no console. Output is attached to the parent terminal when there is one.
#![cfg_attr(all(windows, feature = "window", not(debug_assertions)), windows_subsystem = "windows")]

mod bundle;
mod db;
mod exposure;
#[cfg(feature = "engine")]
mod engine;
mod export;
mod info;
mod learn;
mod marks;
mod rank;
mod raw;
mod scan;
mod series;
mod server;
mod thumbs;
mod watcher;
#[cfg(feature = "window")]
mod window;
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

/// `--engine rust`: in-process ONNX analysis (needs worker/models/*.onnx); otherwise the Python worker.
fn pick_worker(cache: &std::path::Path, procs: usize) -> Option<worker::Config> {
    #[cfg(feature = "engine")]
    if arg("--engine").as_deref() == Some("rust") {
        let c = worker::find_config_engine(arg("--worker-dir"), cache, procs);
        if c.is_none() {
            eprintln!("--engine rust: the ONNX models were not found (worker/models); using the Python worker");
        } else {
            return c;
        }
    }
    worker::find_config(arg("--worker-dir"), cache, procs)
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

/// With the console subsystem off, print to the terminal the program was started from (if any).
#[cfg(all(windows, feature = "window", not(debug_assertions)))]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    unsafe {
        AttachConsole(u32::MAX); // ATTACH_PARENT_PROCESS
    }
}

/// Is the native window wanted? Not with `--no-window` or `--no-browser` (scripts and tests), nor without the feature.
/// A start-up failure: printed, and in the windowed (no console) build also shown in a message box, so it is not silent.
fn fatal(msg: &str) -> ! {
    eprintln!("{msg}");
    #[cfg(all(windows, feature = "window", not(debug_assertions)))]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (wide(msg), wide("Restcull"));
        unsafe {
            MessageBoxW(0, t.as_ptr(), c.as_ptr(), 0x10); // MB_ICONERROR
        }
    }
    std::process::exit(1)
}

fn want_window() -> bool {
    cfg!(feature = "window")
        && !std::env::args().any(|a| a == "--no-window" || a == "--no-browser")
}

fn main() {
    #[cfg(all(windows, feature = "window", not(debug_assertions)))]
    attach_parent_console();
    #[cfg(feature = "engine")]
    if std::env::args().any(|a| a == "--engine-compare") {
        let db = arg("--db").map(PathBuf::from).unwrap_or_else(default_db);
        let cache = arg("--cache").map(PathBuf::from).unwrap_or_else(|| db.parent().unwrap().join("cache"));
        let procs: usize = arg("--procs").and_then(|p| p.parse().ok()).unwrap_or(6);
        let models = worker::find_config_engine(arg("--worker-dir"), &cache, procs).and_then(|c| c.engine);
        match models {
            Some(m) => {
                if let Err(e) = engine::compare(&db, &cache, &m, procs) {
                    eprintln!("compare failed: {e}");
                    std::process::exit(1);
                }
            }
            None => {
                eprintln!("the ONNX models were not found (worker/models)");
                std::process::exit(1);
            }
        }
        return;
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("cannot start the runtime");
    if !want_window() {
        rt.block_on(serve(None));
        return;
    }
    // window mode: the server runs on its own thread, this (main) thread owns the window
    let (tx, rx) = std::sync::mpsc::channel::<(u16, PathBuf)>();
    std::thread::spawn(move || rt.block_on(serve(Some(tx))));
    // no timeout: extracting the support files or migrating a big database can take long; a failed server drops the sender
    match rx.recv() {
        #[cfg(feature = "window")]
        Ok((port, data_dir)) => {
            if let Err(e) = window::run(port, data_dir) {
                eprintln!("Could not open the window ({e}); opening the browser instead.");
                open_browser(&format!("http://127.0.0.1:{port}"));
                loop {
                    std::thread::park(); // keep serving
                }
            }
        }
        _ => std::process::exit(1), // the server failed to start (it printed why)
    }
}

/// `window_tx`: window mode: gets (port, data folder) once the port is bound (or already served by another Restcull).
async fn serve(window_tx: Option<std::sync::mpsc::Sender<(u16, PathBuf)>>) {
    let port: u16 = match arg("--port") {
        None => 47831,
        Some(p) => p.parse().unwrap_or_else(|_| fatal(&format!("--port needs a number (0-65535), got \"{p}\""))),
    };
    let db_path = arg("--db").map(PathBuf::from).unwrap_or_else(default_db);
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).unwrap_or_else(|e| fatal(&format!("Cannot create the database folder {}: {e}", parent.display())));
    }
    let no_browser = std::env::args().any(|a| a == "--no-browser");
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) => {
            if restcull_already_running(port) {
                println!(
                    "Restcull is already running at http://127.0.0.1:{port}: opening it in the browser."
                );
                if let Some(r) = &window_tx {
                    let _ = r.send((port, db_path.parent().unwrap().to_path_buf()));
                    std::future::pending::<()>().await; // the other instance serves; keep this thread (the window) alive
                } else if !no_browser {
                    open_browser(&format!("http://127.0.0.1:{port}"));
                }
                return;
            }
            fatal(&format!("Port {port} is in use by another program or unavailable ({e}). Start with another port, e.g. Restcull.exe --port 47832"));
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port); // --port 0 gives a random port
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
    std::fs::create_dir_all(&cache).unwrap_or_else(|e| fatal(&format!("Cannot create the cache folder {}: {e}", cache.display())));
    let conn = db::open(&db_path).unwrap_or_else(|e| fatal(&format!("Cannot open the database {}: {e}", db_path.display())));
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
        worker: Arc::new(Mutex::new(pick_worker(&cache, procs))),
        setup: Arc::new(Mutex::new(String::new())),
        cache,
    };
    watcher::spawn(&state);
    let ready = state.worker.lock().unwrap().clone();
    match &ready {
        Some(w) if w.engine.is_some() => {
            println!("Analysis engine: Rust (ONNX Runtime), {} threads", w.procs);
        }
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
    if let Some(r) = &window_tx {
        let _ = r.send((port, db_path.parent().unwrap().to_path_buf()));
    } else if !no_browser {
        open_browser(&format!("http://127.0.0.1:{port}"));
    }
    axum::serve(listener, server::router(state))
        .await
        .unwrap_or_else(|e| fatal(&format!("The server stopped: {e}")));
}
