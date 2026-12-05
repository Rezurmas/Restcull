//! Single-file `restcull.exe`: worker scripts, models and `uv` are embedded in it (rust-embed, compressed).
//! At startup they are extracted to `<db folder>\\runtime`, only when they differ (exe update = new scripts,
//! while `.venv` stays, because it lives next to them and is refreshed by the checksum of `requirements.lock`).
//! When the exe has its own `worker` directory beside it (unpacked/dev build), nothing is extracted.
use rust_embed::RustEmbed;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(RustEmbed)]
#[folder = "worker/"]
#[exclude = ".venv/*"]
#[exclude = "__pycache__/*"]
#[exclude = "test_protocol.py"]
struct WorkerFiles;

#[derive(RustEmbed)]
#[folder = "bundle/"]
#[include = "uv.exe"]
#[include = "uv"]
struct Tools;

static RUNTIME: OnceLock<PathBuf> = OnceLock::new();

/// The `runtime` directory (after extraction), if it exists.
pub fn runtime_dir() -> Option<&'static PathBuf> {
    RUNTIME.get()
}

pub fn runtime_worker() -> Option<PathBuf> {
    runtime_dir()
        .map(|r| r.join("worker"))
        .filter(|w| w.join("analyze.py").is_file())
}

pub fn runtime_uv() -> Option<PathBuf> {
    let name = if cfg!(windows) { "uv.exe" } else { "uv" };
    runtime_dir().map(|r| r.join(name)).filter(|p| p.is_file())
}

/// Is a worker embedded in the exe (always in a release, in a dev build it reads from disk).
pub fn has_embedded_worker() -> bool {
    WorkerFiles::get("analyze.py").is_some()
}

fn write_if_changed(dest: &Path, data: &[u8]) -> std::io::Result<bool> {
    if std::fs::read(dest).map(|cur| cur == data).unwrap_or(false) {
        return Ok(false);
    }
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = PathBuf::from(format!("{}.tmp", dest.display()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, dest)?;
    Ok(true)
}

/// Extracts the embedded files into `base`. Returns the number of files written.
pub fn extract(base: &Path) -> Result<usize, String> {
    let mut n = 0;
    for name in WorkerFiles::iter() {
        let f = WorkerFiles::get(&name).ok_or("file missing in the exe")?;
        let dest = base.join("worker").join(name.as_ref());
        n += write_if_changed(&dest, &f.data).map_err(|e| format!("{}: {e}", dest.display()))?
            as usize;
    }
    for name in Tools::iter() {
        let f = Tools::get(&name).ok_or("file missing in the exe")?;
        let dest = base.join(name.as_ref());
        n += write_if_changed(&dest, &f.data).map_err(|e| format!("{}: {e}", dest.display()))?
            as usize;
    }
    let _ = RUNTIME.set(base.to_path_buf());
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_worker_and_is_idempotent() {
        let d = std::env::temp_dir().join(format!("restcull_bundle_{}", std::process::id()));
        let first = extract(&d).unwrap();
        assert!(first >= 3, "written {first}");
        for f in [
            "analyze.py",
            "rawdec.py",
            "requirements.lock",
            "models/yunet.onnx",
        ] {
            assert!(d.join("worker").join(f).is_file(), "{f}");
        }
        assert!(!d.join("worker/test_protocol.py").exists() && !d.join("worker/.venv").exists());
        assert_eq!(
            extract(&d).unwrap(),
            0,
            "a second extraction changes nothing"
        );
        // a modified file goes back to the version from the exe
        std::fs::write(d.join("worker/analyze.py"), "old").unwrap();
        assert_eq!(extract(&d).unwrap(), 1);
        std::fs::remove_dir_all(&d).ok();
    }
}
