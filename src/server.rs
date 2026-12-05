//! HTTP server (axum) on 127.0.0.1 only: API, SSE with progress, and the embedded UI.
use crate::scan::{self, Progress};
use axum::{
    extract::{Path as UrlPath, Query, Request, State},
    http::{header, StatusCode, Uri},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::{stream, Stream, StreamExt};
use rusqlite::{params, Connection};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;

#[derive(RustEmbed)]
#[folder = "ui/dist/"]
struct Assets;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub tx: broadcast::Sender<Progress>,
    pub last: Arc<Mutex<Progress>>,
    pub scanning: Arc<AtomicBool>,
    pub watch_tx: Arc<Mutex<Option<std::sync::mpsc::Sender<PathBuf>>>>,
    pub port: u16,
    pub cache: PathBuf,
    pub xmp_tx: std::sync::mpsc::Sender<i64>,
    pub worker: Arc<Mutex<Option<crate::worker::Config>>>,
    /// message about preparing the analysis environment (first run); empty = nothing to show
    pub setup: Arc<Mutex<String>>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/state", get(get_state))
        .route("/api/dirs", post(add_dir))
        .route("/api/photos", get(get_photos))
        .route("/api/series/{id}", get(get_series))
        .route("/api/faces/{id}", get(get_faces))
        .route("/api/rate", post(rate))
        .route("/api/export", post(export))
        .route("/api/learn", post(learn))
        .route("/api/ls", get(ls))
        .route("/api/events", get(events))
        .route("/api/thumb/{id}", get(get_thumb))
        .route("/api/preview/{id}", get(get_preview))
        .fallback(static_handler)
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Local server protection: only Host and Origin headers pointing at us are accepted
/// (blocks DNS rebinding and requests from other sites open in the same browser).
async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let ok_hosts = [
        format!("127.0.0.1:{}", st.port),
        format!("localhost:{}", st.port),
    ];
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(|h| ok_hosts.iter().any(|o| o == h))
        .unwrap_or(false);
    if !host_ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        let o = origin.to_str().unwrap_or("");
        if !ok_hosts.iter().any(|h| o == format!("http://{h}")) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    next.run(req).await
}

async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let (file, served) = match Assets::get(path) {
        Some(f) => (f, path),
        None => match Assets::get("index.html") {
            Some(f) => (f, "index.html"),
            None => return StatusCode::NOT_FOUND.into_response(),
        },
    };
    let mime = mime_guess::from_path(served).first_or_octet_stream();
    (
        [(header::CONTENT_TYPE, mime.as_ref().to_string())],
        file.data.into_owned(),
    )
        .into_response()
}

fn internal<E: ToString>(e: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

async fn get_state(State(st): State<AppState>) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let dirs = tokio::task::spawn_blocking(move || -> rusqlite::Result<Vec<Value>> {
        let c = db.lock().unwrap();
        let mut q = c.prepare(
            "SELECT d.id, d.path, (SELECT COUNT(*) FROM photos p WHERE p.dir_id=d.id AND p.status='ok')
             FROM dirs d ORDER BY d.id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "path": r.get::<_, String>(1)?, "photos": r.get::<_, i64>(2)?}))
        })?;
        rows.collect()
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    let progress = st.last.lock().unwrap().clone();
    let setup = st.setup.lock().unwrap().clone();
    Ok(Json(
        json!({"dirs": dirs, "progress": progress, "setup": setup}),
    ))
}

#[derive(Deserialize)]
struct AddDir {
    path: String,
}

impl AppState {
    /// Starts watching a folder (JPG/RAW changes trigger a rescan).
    pub fn watch(&self, path: &std::path::Path) {
        if let Some(tx) = self.watch_tx.lock().unwrap().as_ref() {
            let _ = tx.send(path.to_path_buf());
        }
    }
}

async fn add_dir(
    State(st): State<AppState>,
    Json(body): Json<AddDir>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let path = PathBuf::from(body.path.trim().trim_end_matches(['\\', '/']));
    let dir_id = start_scan(&st, path.clone())?;
    st.watch(&path);
    Ok(Json(json!({"dir_id": dir_id})))
}

/// Runs the scan and the whole pipeline (thumbnails, series, analysis, ranking) in a separate thread.
/// Err(409) when the previous pipeline is still running.
pub fn start_scan(st: &AppState, path: PathBuf) -> Result<i64, (StatusCode, String)> {
    if !path.is_dir() {
        return Err((StatusCode::BAD_REQUEST, "not an existing folder".into()));
    }
    if st.scanning.swap(true, Ordering::SeqCst) {
        return Err((StatusCode::CONFLICT, "a scan is already running".into()));
    }
    let path_str = path.to_string_lossy().into_owned();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let dir_id: i64 = {
        let c = st.db.lock().unwrap();
        let r = c
            .execute(
                "INSERT OR IGNORE INTO dirs(path, added_at) VALUES (?1, ?2)",
                params![path_str, now],
            )
            .and_then(|_| {
                c.query_row(
                    "SELECT id FROM dirs WHERE path = ?1",
                    params![path_str],
                    |r| r.get(0),
                )
            });
        match r {
            Ok(id) => id,
            Err(e) => {
                st.scanning.store(false, Ordering::SeqCst);
                return Err(internal(e));
            }
        }
    };
    let st2 = st.clone();
    std::thread::spawn(move || {
        let emit = |p: &Progress| {
            *st2.last.lock().unwrap() = p.clone();
            let _ = st2.tx.send(p.clone());
        };
        // worker config fetched here because a guard in the `match` argument would live to its end and block the second `lock()` below
        let rawcfg = st2.worker.lock().unwrap().clone();
        match scan::scan_dir(&st2.db, dir_id, path, &emit) {
            Err(e) => emit(&Progress {
                phase: "scan".into(),
                dir_id,
                finished: true,
                error: Some(e),
                ..Default::default()
            }),
            Ok(base) => match crate::thumbs::run_thumbs(
                &st2.db,
                &st2.cache,
                rawcfg.as_ref(),
                dir_id,
                &base,
                &emit,
            ) {
                Ok(mut p) => {
                    p.phase = "series".into();
                    emit(&p);
                    let r = {
                        let mut c = st2.db.lock().unwrap();
                        crate::series::regroup(&mut c, dir_id)
                    };
                    match r {
                        Ok(_) => p.error = None,
                        Err(e) => p.error = Some(format!("series grouping: {e}")),
                    }
                    let cfg = st2.worker.lock().unwrap().clone();
                    if let Some(cfg) = &cfg {
                        match crate::worker::run_analysis(
                            &st2.db, &st2.cache, dir_id, cfg, &p, &emit,
                        ) {
                            Ok(a) => p = a,
                            Err(e) => p.error = Some(e),
                        }
                    }
                    p.phase = "rank".into();
                    emit(&p);
                    let rr = {
                        let mut c = st2.db.lock().unwrap();
                        crate::rank::rank_dir(&mut c, dir_id)
                    };
                    if let Err(e) = rr {
                        p.error = Some(format!("ranking: {e}"));
                    }
                    p.finished = true;
                    emit(&p);
                }
                Err(e) => emit(&Progress {
                    phase: "thumbs".into(),
                    dir_id,
                    finished: true,
                    error: Some(e),
                    ..Default::default()
                }),
            },
        }
        st2.scanning.store(false, Ordering::SeqCst);
    });
    Ok(dir_id)
}

#[derive(Deserialize)]
struct PhotosQuery {
    dir: i64,
    /// cursor: (order_key, id) of the last photo received
    after_key: Option<i64>,
    after_id: Option<i64>,
    limit: Option<i64>,
}

async fn get_photos(
    State(st): State<AppState>,
    Query(q): Query<PhotosQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let out = tokio::task::spawn_blocking(move || -> rusqlite::Result<Value> {
        let c = db.lock().unwrap();
        let limit = q.limit.unwrap_or(200).clamp(1, 1000);
        let mut s = c.prepare(
            "SELECT p.id, p.name, p.size, p.order_key, p.thumb_ok, p.width, p.height, p.rating,
                    p.series_id, p.series_pos, (SELECT count FROM series s WHERE s.id=p.series_id),
                    p.flag_eyes, p.flag_blur, p.face_count, p.score,
                    EXISTS(SELECT 1 FROM series s WHERE s.id=p.series_id AND s.suggested_photo_id=p.id),
                    p.raw_path IS NOT NULL
             FROM photos p
             WHERE p.dir_id=?1 AND p.status='ok'
               AND (p.order_key > ?2 OR (p.order_key = ?2 AND p.id > ?3))
             ORDER BY p.order_key, p.id LIMIT ?4",
        )?;
        let items: Vec<Value> = s
            .query_map(params![q.dir, q.after_key.unwrap_or(i64::MIN), q.after_id.unwrap_or(0), limit], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?,
                          "size": r.get::<_, i64>(2)?, "order_key": r.get::<_, i64>(3)?,
                          "thumb_ok": r.get::<_, i64>(4)?, "width": r.get::<_, Option<i64>>(5)?,
                          "height": r.get::<_, Option<i64>>(6)?,
                          "rating": r.get::<_, Option<i64>>(7)?,
                          "series_id": r.get::<_, Option<i64>>(8)?, "series_pos": r.get::<_, Option<i64>>(9)?,
                          "series_count": r.get::<_, Option<i64>>(10)?,
                          "flag_eyes": r.get::<_, i64>(11)?, "flag_blur": r.get::<_, i64>(12)?,
                          "face_count": r.get::<_, i64>(13)?, "score": r.get::<_, Option<f64>>(14)?,
                          "suggested": r.get::<_, i64>(15)? != 0,
                          // 0 = JPG only, 1 = RAW only, 2 = RAW + JPG pair
                          "raw": if r.get::<_, i64>(16)? != 0 { 2 } else if crate::raw::is_raw(std::path::Path::new(&r.get::<_, String>(1)?)) { 1 } else { 0 }}))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let total: i64 = c.query_row(
            "SELECT COUNT(*) FROM photos WHERE dir_id=?1 AND status='ok'",
            params![q.dir],
            |r| r.get(0),
        )?;
        Ok(json!({"items": items, "total": total}))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    Ok(Json(out))
}

async fn events(State(st): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let first = st.last.lock().unwrap().clone();
    let rx = st.tx.subscribe();
    let live = BroadcastStream::new(rx).filter_map(|r| async move { r.ok() });
    let s = stream::once(async move { first }).chain(live).map(|p| {
        Ok(Event::default()
            .json_data(p)
            .unwrap_or_else(|_| Event::default().data("{}")))
    });
    Sse::new(s).keep_alive(KeepAlive::default())
}

async fn serve_cached(path: PathBuf, req_headers: &header::HeaderMap) -> Response {
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) => m,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let etag = format!("\"{:x}-{:x}\"", mtime, meta.len());
    let hit = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        == Some(etag.as_str());
    if hit {
        return (StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response();
    }
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "image/jpeg".to_string()),
                (header::CACHE_CONTROL, "private, no-cache".to_string()),
                (header::ETAG, etag),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn get_thumb(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    headers: header::HeaderMap,
) -> Response {
    serve_cached(crate::thumbs::thumb_path(&st.cache, id), &headers).await
}

async fn get_preview(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    headers: header::HeaderMap,
) -> Response {
    serve_cached(crate::thumbs::preview_path(&st.cache, id), &headers).await
}

#[derive(Deserialize)]
struct RateBody {
    photo_id: i64,
    /// -1 = rejected, 0 = clear, 1..5 = stars
    rating: i64,
}

async fn rate(
    State(st): State<AppState>,
    Json(b): Json<RateBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if !(-1..=5).contains(&b.rating) {
        return Err((
            StatusCode::BAD_REQUEST,
            "rating must be in the range -1..5".into(),
        ));
    }
    let db = st.db.clone();
    let new: Option<i64> = if b.rating == 0 { None } else { Some(b.rating) };
    let n = tokio::task::spawn_blocking(move || {
        let c = db.lock().unwrap();
        c.execute(
            "UPDATE photos SET rating=?2 WHERE id=?1 AND status='ok'",
            params![b.photo_id, new],
        )
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    if n == 0 {
        return Err((StatusCode::NOT_FOUND, "no such photo".into()));
    }
    let _ = st.xmp_tx.send(b.photo_id);
    Ok(Json(json!({"photo_id": b.photo_id, "rating": new})))
}

#[derive(Deserialize)]
struct ExportBody {
    dir_id: i64,
    /// "move_rejected" | "copy_picks"
    action: String,
    min_rating: Option<i64>,
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    dest: crate::export::Dest,
}

async fn export(
    State(st): State<AppState>,
    Json(b): Json<ExportBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if !matches!(b.action.as_str(), "move_rejected" | "copy_picks") {
        return Err((StatusCode::BAD_REQUEST, "unknown action".into()));
    }
    // during a scan files are being read and processed: we do not touch them (a dry run is allowed)
    let guard = !b.dry_run;
    if guard && st.scanning.swap(true, Ordering::SeqCst) {
        return Err((
            StatusCode::CONFLICT,
            "a scan is running, try again in a moment".into(),
        ));
    }
    let db = st.db.clone();
    let r = tokio::task::spawn_blocking(move || {
        let c = db.lock().unwrap();
        match b.action.as_str() {
            "move_rejected" => crate::export::move_rejected(&c, b.dir_id, b.dry_run, &b.dest),
            _ => crate::export::copy_picks(
                &c,
                b.dir_id,
                b.min_rating.unwrap_or(4),
                b.dry_run,
                &b.dest,
            ),
        }
    })
    .await;
    if guard {
        st.scanning.store(false, Ordering::SeqCst);
    }
    let s = r
        .map_err(internal)?
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(serde_json::to_value(s).map_err(internal)?))
}

#[derive(Deserialize)]
struct LearnBody {
    dir_id: i64,
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    reset: bool,
    min_decisions: Option<usize>,
}

/// Learns suggestion weights from the user's ratings; after adopting new weights (or a reset) it recomputes the catalogue ranking.
async fn learn(
    State(st): State<AppState>,
    Json(b): Json<LearnBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let r = tokio::task::spawn_blocking(move || -> Result<crate::learn::Report, String> {
        let mut c = db.lock().unwrap();
        let rep = crate::learn::learn(
            &c,
            b.dir_id,
            b.min_decisions.unwrap_or(crate::learn::MIN_DECISIONS),
            b.reset,
            b.dry_run,
        )?;
        if b.reset || rep.adopted {
            crate::rank::rank_dir(&mut c, b.dir_id)?;
        }
        Ok(rep)
    })
    .await
    .map_err(internal)?
    .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(serde_json::to_value(r).map_err(internal)?))
}

#[derive(Deserialize)]
struct LsQuery {
    path: Option<String>,
}

/// Folder browser for the UI: subfolders of the given path (without a path: drives and shortcuts to common places).
async fn ls(Query(q): Query<LsQuery>) -> Result<Json<Value>, (StatusCode, String)> {
    tokio::task::spawn_blocking(move || -> Result<Value, (StatusCode, String)> {
        let path = q.path.unwrap_or_default();
        let path = path.trim();
        if path.is_empty() {
            let mut roots: Vec<Value> = Vec::new();
            if let Some(h) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
                for (label, sub) in [
                    ("Desktop", "Desktop"),
                    ("Pictures", "Pictures"),
                    ("Documents", "Documents"),
                    ("Downloads", "Downloads"),
                ] {
                    let p = h.join(sub);
                    if p.is_dir() {
                        roots.push(json!({"name": label, "path": p.to_string_lossy()}));
                    }
                }
            }
            for l in b'A'..=b'Z' {
                let p = format!("{}:\\", l as char);
                if std::path::Path::new(&p).exists() {
                    roots.push(json!({"name": p.clone(), "path": p}));
                }
            }
            return Ok(json!({"path": "", "parent": null, "dirs": roots, "jpgs": 0}));
        }
        let p = PathBuf::from(path);
        let rd = std::fs::read_dir(&p).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("cannot open the folder: {e}"),
            )
        })?;
        let (mut dirs, mut jpgs) = (Vec::new(), 0u64);
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if !name.starts_with('$') && !name.starts_with('.') {
                    dirs.push(name);
                }
            } else if crate::raw::is_photo(std::path::Path::new(&name)) {
                jpgs += 1;
            }
        }
        dirs.sort_by_key(|n| n.to_lowercase());
        let items: Vec<Value> = dirs
            .into_iter()
            .map(|n| json!({"name": n.clone(), "path": p.join(&n).to_string_lossy()}))
            .collect();
        // parent: None at a drive root, then the UI goes back to the list of drives
        let parent = p
            .parent()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(json!({"path": p.to_string_lossy(), "parent": parent, "dirs": items, "jpgs": jpgs}))
    })
    .await
    .map_err(internal)?
    .map(Json)
}

async fn get_series(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let out = tokio::task::spawn_blocking(move || -> rusqlite::Result<Option<Value>> {
        let c = db.lock().unwrap();
        let count: Option<i64> = c.query_row("SELECT count FROM series WHERE id=?1", params![id], |r| r.get(0)).ok();
        let Some(count) = count else { return Ok(None) };
        let mut s = c.prepare(
            "SELECT id, name, rating, series_pos FROM photos WHERE series_id=?1 AND status='ok' ORDER BY series_pos",
        )?;
        let items: Vec<Value> = s
            .query_map(params![id], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?,
                          "rating": r.get::<_, Option<i64>>(2)?, "series_pos": r.get::<_, Option<i64>>(3)?}))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(json!({"id": id, "count": count, "items": items})))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    out.map(Json)
        .ok_or((StatusCode::NOT_FOUND, "no such series".into()))
}

async fn get_faces(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let out = tokio::task::spawn_blocking(move || -> rusqlite::Result<Value> {
        let c = db.lock().unwrap();
        let mut s = c.prepare(
            "SELECT idx, x, y, w, h, landmarks_ok, blink_l, blink_r, smile, sharp_rel, eyes_flag, blur_flag, track
             FROM faces WHERE photo_id=?1 ORDER BY idx",
        )?;
        let faces: Vec<Value> = s
            .query_map(params![id], |r| {
                let (bl, br): (Option<f64>, Option<f64>) = (r.get(6)?, r.get(7)?);
                let blink = match (bl, br) {
                    (Some(a), Some(b)) => Some((a + b) / 2.0),
                    _ => None,
                };
                Ok(json!({"idx": r.get::<_, i64>(0)?,
                          "box": [r.get::<_, f64>(1)?, r.get::<_, f64>(2)?, r.get::<_, f64>(3)?, r.get::<_, f64>(4)?],
                          "lm": r.get::<_, i64>(5)? != 0, "blink": blink, "smile": r.get::<_, Option<f64>>(8)?,
                          "sharp_rel": r.get::<_, Option<f64>>(9)?, "eyes_flag": r.get::<_, i64>(10)?,
                          "blur_flag": r.get::<_, i64>(11)?, "track": r.get::<_, Option<i64>>(12)?}))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(json!({"photo_id": id, "faces": faces}))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    Ok(Json(out))
}
