//! Phase 5: supervisor of the Python processes (analyze.py). Each process has its own keeper thread with its own child;
//! jobs go as a JSON line on stdin, replies come back as a JSON line on stdout. A crash, hang or death of
//! the process = kill it and start a new child, the job is retried once. Results are written by a single thread
//! (the coordinator) in batches inside a transaction.
use crate::scan::Progress;
use rusqlite::{params, Connection};
use serde::Deserialize;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc, Mutex,
    },
    time::Duration,
};

pub const ANALYSIS_VER: i64 = 1;
const START_TIMEOUT: Duration = Duration::from_secs(90);
const JOB_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug)]
pub struct Config {
    pub python: PathBuf,
    pub script: PathBuf,
    pub procs: usize,
    pub log_dir: PathBuf,
}

/// Candidates for the `worker` directory: `--worker-dir`, next to the exe, the project directory (when run with `cargo run`).
fn candidates(arg: Option<String>) -> Vec<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(a) = arg {
        cands.push(PathBuf::from(a));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            cands.push(d.join("worker"));
        }
    }
    // the project directory only when running from `target\` (dev); the portable build must not depend on the building machine's path
    let from_target = std::env::current_exe()
        .map(|e| e.components().any(|c| c.as_os_str() == "target"))
        .unwrap_or(false);
    if from_target {
        cands.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worker"));
    }
    // files extracted from inside the exe (single-file build)
    if let Some(w) = crate::bundle::runtime_worker() {
        cands.push(w);
    }
    cands
}

fn venv_python(d: &Path) -> PathBuf {
    if cfg!(windows) {
        d.join(".venv").join("Scripts").join("python.exe")
    } else {
        d.join(".venv").join("bin").join("python")
    }
}

/// Looks for a ready worker (with `.venv` and `analyze.py`).
pub fn find_config(arg: Option<String>, cache: &Path, procs: usize) -> Option<Config> {
    for d in candidates(arg) {
        let d = std::path::absolute(&d).unwrap_or(d);
        let (python, script) = (venv_python(&d), d.join("analyze.py"));
        if python.is_file() && script.is_file() {
            return Some(Config {
                python,
                script,
                procs: procs.max(1),
                log_dir: cache.join("logs"),
            });
        }
    }
    None
}

/// Fallback RAW decoding (LibRaw): `rawdec.py` writes `cache/rawdec/<id>.jpg`. Returns the ids that succeeded.
/// Files are split into groups of a few and decoded in parallel, each group in a separate Python process.
pub fn decode_raws(
    cfg: &Config,
    cache: &Path,
    files: &[(i64, String)],
) -> std::collections::HashSet<i64> {
    use rayon::prelude::*;
    let script = cfg.script.with_file_name("rawdec.py");
    let out_dir = cache.join("rawdec");
    if !script.is_file() {
        return Default::default();
    }
    let groups: Vec<&[(i64, String)]> = files.chunks(6).collect();
    let pool = match rayon::ThreadPoolBuilder::new()
        .num_threads(cfg.procs.clamp(1, 6))
        .build()
    {
        Ok(p) => p,
        Err(_) => return Default::default(),
    };
    let done: Vec<Vec<i64>> = pool.install(|| {
        groups
            .par_iter()
            .map(|g| decode_group(cfg, &script, &out_dir, g))
            .collect()
    });
    done.into_iter().flatten().collect()
}

fn decode_group(cfg: &Config, script: &Path, out_dir: &Path, files: &[(i64, String)]) -> Vec<i64> {
    let mut cmd = Command::new(&cfg.python);
    cmd.arg("-X")
        .arg("utf8")
        .arg(script)
        .arg(out_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(mut child) = cmd.spawn() else {
        return vec![];
    };
    if let Some(mut stdin) = child.stdin.take() {
        for (id, path) in files {
            let _ = writeln!(stdin, "{id}\t{path}");
        }
    } // closing stdin ends the script after the last file
    let mut ok = Vec::new();
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let mut it = line.split_whitespace();
            if let (Some(id), Some("ok")) =
                (it.next().and_then(|i| i.parse::<i64>().ok()), it.next())
            {
                ok.push(id);
            }
        }
    }
    let _ = child.wait();
    ok
}

const LOCK_HASH_FILE: &str = "lock.hash";

/// FNV-1a checksum of `requirements.lock` (stable across Rust versions, unlike DefaultHasher).
fn lock_hash(lock: &Path) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in std::fs::read(lock).unwrap_or_default() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Does the `.venv` environment match the current `requirements.lock` (e.g. an exe update brought a new library).
pub fn env_in_sync(cfg: &Config) -> bool {
    let lock = cfg.script.with_file_name("requirements.lock");
    let marker = cfg
        .python
        .parent()
        .and_then(|p| p.parent())
        .map(|v| v.join(LOCK_HASH_FILE));
    match marker.and_then(|m| std::fs::read_to_string(m).ok()) {
        Some(h) => h.trim() == lock_hash(&lock),
        None => false,
    }
}

/// Fetches missing packages from `requirements.lock` (idempotent; when everything is there `uv` downloads nothing) and stores the checksum.
pub fn sync_env(cfg: &Config, uv: &Path) -> Result<(), String> {
    let lock = cfg.script.with_file_name("requirements.lock");
    if !lock.is_file() {
        return Err("requirements.lock is missing".into());
    }
    let mut cmd = Command::new(uv);
    cmd.arg("pip")
        .arg("install")
        .arg("--python")
        .arg(&cfg.python)
        .arg("-r")
        .arg(&lock)
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("uv: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .lines()
            .last()
            .unwrap_or("install error")
            .to_string());
    }
    if let Some(v) = cfg.python.parent().and_then(|p| p.parent()) {
        let _ = std::fs::write(v.join(LOCK_HASH_FILE), lock_hash(&lock));
    }
    Ok(())
}

/// A worker directory that lacks only the Python environment (has `analyze.py` and `requirements.lock`).
pub fn find_unprepared(arg: Option<String>) -> Option<PathBuf> {
    candidates(arg)
        .into_iter()
        .find(|d| d.join("analyze.py").is_file() && d.join("requirements.lock").is_file())
}

/// `uv` next to the exe (portable build) or from PATH.
pub fn find_uv() -> Option<PathBuf> {
    let name = if cfg!(windows) { "uv.exe" } else { "uv" };
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        if d.join(name).is_file() {
            return Some(d.join(name));
        }
    }
    if let Some(u) = crate::bundle::runtime_uv() {
        return Some(u);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// First run: creates `.venv` (Python 3.12) and installs dependencies exactly from `requirements.lock`.
/// On failure it cleans up the unfinished `.venv` so the next launch tries from scratch.
pub fn bootstrap_venv(dir: &Path, uv: &Path) -> Result<(), String> {
    // uv computes relative paths from current_dir, so we make everything absolute
    let dir_abs = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let (dir, uv) = (
        dir_abs.as_path(),
        std::path::absolute(uv).unwrap_or_else(|_| uv.to_path_buf()),
    );
    let uv = uv.as_path();
    let venv = dir.join(".venv");
    let run = |args: &[&str]| -> Result<(), String> {
        let out = Command::new(uv)
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("uv: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let msg = String::from_utf8_lossy(&out.stderr);
            Err(format!(
                "uv {}: {}",
                args.first().unwrap_or(&""),
                msg.lines().last().unwrap_or("error")
            ))
        }
    };
    let res = run(&["venv", "--python", "3.12", ".venv"]).and_then(|_| {
        let py = venv_python(dir);
        run(&[
            "pip",
            "install",
            "--python",
            &py.to_string_lossy(),
            "-r",
            "requirements.lock",
        ])
    });
    if res.is_err() {
        let _ = std::fs::remove_dir_all(&venv);
    } else {
        let _ = std::fs::write(
            venv.join(LOCK_HASH_FILE),
            lock_hash(&dir.join("requirements.lock")),
        );
    }
    res
}

#[derive(Debug)]
pub struct FaceOut {
    pub box_: Option<Vec<f64>>,
    pub score: Option<f64>,
    pub lm: Option<bool>,
    pub blink: Option<Vec<f64>>,
    pub smile: Option<Vec<f64>>,
    pub sharp: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct RawFace {
    #[serde(rename = "box")]
    box_: Option<Vec<f64>>,
    score: Option<f64>,
    lm: Option<bool>,
    blink: Option<Vec<f64>>,
    smile: Option<Vec<f64>>,
    sharp: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Resp {
    id: Option<i64>,
    ok: Option<bool>,
    err: Option<String>,
    global_sharp: Option<f64>,
    faces: Option<Vec<RawFace>>,
    ready: Option<bool>,
}

#[derive(Debug)]
pub struct Analysis {
    pub global_sharp: f64,
    pub faces: Vec<FaceOut>,
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
}

impl Proc {
    fn spawn(cfg: &Config, n: usize) -> Result<Proc, String> {
        std::fs::create_dir_all(&cfg.log_dir).ok();
        // stderr to a file, not to null: MediaPipe on Windows crashes without a proper stderr
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(cfg.log_dir.join(format!("worker-{n}.log")))
            .map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&cfg.python);
        cmd.arg("-X")
            .arg("utf8")
            .arg(&cfg.script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("worker start: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let out = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let mut p = Proc { child, stdin, rx };
        match p.rx.recv_timeout(START_TIMEOUT) {
            Ok(l)
                if serde_json::from_str::<Resp>(&l)
                    .map(|r| r.ready == Some(true))
                    .unwrap_or(false) =>
            {
                Ok(p)
            }
            Ok(l) => {
                p.kill();
                Err(format!("worker did not report ready: {l}"))
            }
            Err(_) => {
                p.kill();
                Err("worker did not start".into())
            }
        }
    }

    fn kill(&mut self) {
        // the venv launcher on Windows starts the real interpreter as a child process: we kill the whole tree
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill")
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000)
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn ask(&mut self, id: i64, path: &Path) -> Result<Resp, String> {
        let req = serde_json::json!({"id": id, "path": path.to_string_lossy()});
        writeln!(self.stdin, "{req}").map_err(|e| format!("write to worker: {e}"))?;
        self.stdin.flush().map_err(|e| e.to_string())?;
        loop {
            match self.rx.recv_timeout(JOB_TIMEOUT) {
                Ok(l) => {
                    let r: Resp =
                        serde_json::from_str(&l).map_err(|e| format!("bad worker reply: {e}"))?;
                    if r.id == Some(id) {
                        return Ok(r);
                    }
                    // a reply for a different id (e.g. late, after a restart) is ignored
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err("worker is not responding (timeout)".into())
                }
                Err(RecvTimeoutError::Disconnected) => return Err("worker exited".into()),
            }
        }
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        self.kill();
    }
}

type Outcome = (i64, Result<Analysis, String>);

fn run_job(
    cfg: &Config,
    n: usize,
    slot: &mut Option<Proc>,
    id: i64,
    path: &Path,
) -> Result<Analysis, String> {
    let mut last_err = String::new();
    for attempt in 0..2 {
        if slot.is_none() {
            match Proc::spawn(cfg, n) {
                Ok(p) => *slot = Some(p),
                Err(e) => {
                    last_err = e;
                    continue;
                }
            }
        }
        match slot.as_mut().unwrap().ask(id, path) {
            Ok(r) => {
                return if r.ok == Some(true) {
                    Ok(Analysis {
                        global_sharp: r.global_sharp.unwrap_or(0.0),
                        faces: r
                            .faces
                            .unwrap_or_default()
                            .into_iter()
                            .map(|f| FaceOut {
                                box_: f.box_,
                                score: f.score,
                                lm: f.lm,
                                blink: f.blink,
                                smile: f.smile,
                                sharp: f.sharp,
                            })
                            .collect(),
                    })
                } else {
                    // data error (e.g. missing file): the process is healthy, a retry would not help
                    Err(r.err.unwrap_or_else(|| "unknown worker error".into()))
                };
            }
            Err(e) => {
                // damaged process: kill it and try with a new one
                last_err = format!("{e} (attempt {})", attempt + 1);
                *slot = None;
            }
        }
    }
    Err(last_err)
}

fn store(c: &mut Connection, batch: &[Outcome]) -> Result<(), String> {
    let e = |x: rusqlite::Error| x.to_string();
    let tx = c.transaction().map_err(e)?;
    for (id, r) in batch {
        match r {
            Ok(a) => {
                tx.execute(
                    "UPDATE photos SET analysis_ver=?2, global_sharp=?3 WHERE id=?1",
                    params![id, ANALYSIS_VER, a.global_sharp],
                )
                .map_err(e)?;
                tx.execute("DELETE FROM faces WHERE photo_id=?1", params![id])
                    .map_err(e)?;
                for (idx, f) in a.faces.iter().enumerate() {
                    let b = f.box_.clone().unwrap_or_default();
                    let blink = f.blink.clone();
                    let smile = f
                        .smile
                        .as_ref()
                        .map(|s| s.iter().sum::<f64>() / s.len().max(1) as f64);
                    tx.execute(
                        "INSERT INTO faces(photo_id, idx, x, y, w, h, det_score, landmarks_ok, blink_l, blink_r, smile, sharp)
                         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                        params![
                            id,
                            idx as i64,
                            b.first(),
                            b.get(1),
                            b.get(2),
                            b.get(3),
                            f.score,
                            f.lm.unwrap_or(false) as i64,
                            blink.as_ref().and_then(|v| v.first().copied()),
                            blink.as_ref().and_then(|v| v.get(1).copied()),
                            smile,
                            f.sharp
                        ],
                    )
                    .map_err(e)?;
                }
            }
            Err(msg) => {
                eprintln!("analysis of photo {id}: {msg}");
                tx.execute("UPDATE photos SET analysis_ver=-1 WHERE id=?1", params![id])
                    .map_err(e)?;
            }
        }
    }
    tx.commit().map_err(e)
}

pub fn run_analysis(
    db: &Arc<Mutex<Connection>>,
    cache: &Path,
    dir_id: i64,
    cfg: &Config,
    base: &Progress,
    emit: &dyn Fn(&Progress),
) -> Result<Progress, String> {
    let jobs: Vec<(i64, PathBuf)> = {
        let c = db.lock().unwrap();
        let mut q = c
            .prepare(
                "SELECT id FROM photos WHERE dir_id=?1 AND status='ok' AND thumb_ok=1
                   AND (analysis_ver IS NULL OR analysis_ver=0) ORDER BY order_key, id",
            )
            .map_err(|e| e.to_string())?;
        let rows = q
            .query_map(params![dir_id], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        let ids: Vec<i64> = rows
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string())?;
        ids.into_iter()
            .map(|id| (id, crate::thumbs::preview_path(cache, id)))
            .collect()
    };
    let total = jobs.len();
    let mut p = Progress {
        phase: "analyze".into(),
        done: 0,
        total: total as u64,
        failed: 0,
        finished: false,
        error: None,
        ..base.clone()
    };
    emit(&p);
    if total == 0 {
        return Ok(p);
    }
    let queue = Arc::new(Mutex::new(VecDeque::from(jobs)));
    let (tx, rx) = mpsc::channel::<Outcome>();
    let nproc = cfg.procs.min(total);
    let mut handles = Vec::new();
    for n in 0..nproc {
        let (queue, tx, cfg) = (queue.clone(), tx.clone(), cfg.clone());
        handles.push(std::thread::spawn(move || {
            let mut slot: Option<Proc> = None;
            loop {
                let job = queue.lock().unwrap().pop_front();
                let Some((id, path)) = job else { break };
                let r = run_job(&cfg, n, &mut slot, id, &path);
                if tx.send((id, r)).is_err() {
                    break;
                }
            }
        }));
    }
    drop(tx);
    let mut got = 0usize;
    let mut batch: Vec<Outcome> = Vec::new();
    while got < total {
        match rx.recv() {
            Ok(o) => batch.push(o),
            Err(_) => break, // all keepers have finished
        }
        while batch.len() < 32 {
            match rx.try_recv() {
                Ok(o) => batch.push(o),
                Err(_) => break,
            }
        }
        p.failed += batch.iter().filter(|(_, r)| r.is_err()).count() as u64;
        got += batch.len();
        {
            let mut c = db.lock().unwrap();
            store(&mut c, &batch)?;
        }
        batch.clear();
        p.done = got as u64;
        emit(&p);
    }
    for h in handles {
        let _ = h.join();
    }
    if got < total {
        return Err(format!("analysis interrupted: {got}/{total}"));
    }
    Ok(p)
}
