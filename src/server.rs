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
use rusqlite::{params, Connection, OptionalExtension};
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
    pub xmp_tx: crate::xmp::XmpTx,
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
        .route("/api/mark", post(mark))
        .route("/api/export", post(export))
        .route("/api/learn", post(learn))
        .route("/api/sensitivity", post(set_sensitivity))
        .route("/api/ls", get(ls))
        .route("/api/events", get(events))
        .route("/api/thumb/{id}", get(get_thumb))
        .route("/api/preview/{id}", get(get_preview))
        .route("/api/full/{id}", get(get_full))
        .route("/api/info/{id}", get(get_info))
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
    let (dirs, level) = tokio::task::spawn_blocking(move || -> rusqlite::Result<(Vec<Value>, &'static str)> {
        let c = db.lock().unwrap();
        let mut q = c.prepare(
            "SELECT d.id, d.path, (SELECT COUNT(*) FROM photos p WHERE p.dir_id=d.id AND p.status='ok')
             FROM dirs d ORDER BY d.id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "path": r.get::<_, String>(1)?, "photos": r.get::<_, i64>(2)?}))
        })?;
        let dirs = rows.collect::<rusqlite::Result<Vec<Value>>>()?;
        Ok((dirs, crate::exposure::load_level(&c).name()))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    let progress = st.last.lock().unwrap().clone();
    let setup = st.setup.lock().unwrap().clone();
    Ok(Json(
        json!({"dirs": dirs, "progress": progress, "setup": setup, "sensitivity": level}),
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
    let path = clean_dir_path(&body.path);
    let dir_id = start_scan(&st, path.clone())?;
    st.watch(&path);
    Ok(Json(json!({"dir_id": dir_id})))
}

/// Trims spaces and trailing separators, but keeps a drive root intact: on Windows `C:` means "the current folder of drive C",
/// not the root, so `C:\\` must stay `C:\\`.
fn clean_dir_path(raw: &str) -> PathBuf {
    let t = raw.trim().trim_end_matches(['\\', '/']);
    let b = t.as_bytes();
    if b.len() == 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return PathBuf::from(format!("{t}\\"));
    }
    PathBuf::from(t)
}

/// Resets `scanning` when the pipeline thread ends, also when it panics.
struct ScanGuard(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Drop for ScanGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Runs the scan and the whole pipeline (thumbnails, series, analysis, ranking) in a separate thread.
/// Err(409) when the previous pipeline is still running.
pub fn start_scan(st: &AppState, mut path: PathBuf) -> Result<i64, (StatusCode, String)> {
    if !path.is_dir() {
        return Err((StatusCode::BAD_REQUEST, "not an existing folder".into()));
    }
    if st.scanning.swap(true, Ordering::SeqCst) {
        return Err((StatusCode::CONFLICT, "a scan is already running".into()));
    }
    let mut path_str = path.to_string_lossy().into_owned();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let dir_id: i64 = {
        let c = st.db.lock().unwrap();
        // A folder inside another added folder (or the reverse) would fight over the same photo rows (`photos.path` is unique).
        let norm = |p: &str| p.replace('/', "\\").trim_end_matches('\\').to_lowercase();
        let mine = norm(&path_str);
        let known: Vec<String> = c
            .prepare("SELECT path FROM dirs")
            .and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>())
            .unwrap_or_default();
        // a folder that is already added may always be rescanned
        let clash: Option<String> = known
            .iter()
            .filter(|_| !known.iter().any(|o| norm(o) == mine))
            .cloned()
            .find(|o| {
                let o = norm(o);
                o != mine && (o.starts_with(&format!("{mine}\\")) || mine.starts_with(&format!("{o}\\")))
            });
        if let Some(o) = clash {
            st.scanning.store(false, Ordering::SeqCst);
            return Err((StatusCode::BAD_REQUEST, format!("overlaps the folder already added: {o}")));
        }
        // the same folder written differently (`c:\pics`, `C:\Pics\`): reuse the stored row and spelling, so there is
        // no second `dirs` row and the photo paths stay identical to the ones already in the database
        if let Some(o) = known.iter().find(|o| norm(o) == mine) {
            path_str = o.clone();
            path = PathBuf::from(o);
        }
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
        let _guard = ScanGuard(st2.scanning.clone());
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
                    // exposure and softness numbers from the thumbnails (independent of the face worker)
                    if let Err(e) = crate::exposure::run_metrics(&st2.db, &st2.cache, dir_id) {
                        let msg = format!("exposure metrics: {e}");
                        p.error = Some(match p.error.take() {
                            Some(prev) => format!("{prev}; {msg}"),
                            None => msg,
                        });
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
                    p.raw_path IS NOT NULL, p.label, p.pick, p.exif_ts,
                    p.flag_exp, p.flag_soft, p.ev, p.clip_hi, p.clip_lo, p.aniso,
                    json_extract(p.compo, '$.score'), p.blur_note, p.blur_type, p.blur_model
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
                          "label": r.get::<_, Option<String>>(17)?, "pick": r.get::<_, i64>(18)? != 0,
                          "exif_ts": r.get::<_, Option<i64>>(19)?,
                          // exposure: 0 fine, 1 over, 2 under; soft: much less sharp than the sharpest frame of its series
                          "flag_exp": r.get::<_, i64>(20)?, "flag_soft": r.get::<_, i64>(21)?,
                          "ev": r.get::<_, Option<f64>>(22)?, "clip_hi": r.get::<_, Option<f64>>(23)?,
                          "clip_lo": r.get::<_, Option<f64>>(24)?, "aniso": r.get::<_, Option<f64>>(25)?,
                          // composition score 1..5 from the composition model (null without it); details in /api/faces
                          "compo_score": r.get::<_, Option<f64>>(26)?,
                          // face blur model (rank.rs NOTE_*): 0 none, 1 out of the focal plane, 2 check, 3 blurry;
                          // type 1 defocus, 2 motion; blur_model 1 when the blur flag comes from the model
                          "blur_note": r.get::<_, i64>(27)?, "blur_type": r.get::<_, i64>(28)?,
                          "blur_model": r.get::<_, i64>(29)?,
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

/// (path, raw_path) of a photo that is still on disk.
fn photo_paths(db: &Mutex<Connection>, id: i64) -> Option<(String, Option<String>)> {
    let c = db.lock().unwrap();
    c.query_row(
        "SELECT path, raw_path FROM photos WHERE id=?1 AND status='ok'",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .ok()
}

/// Limits the concurrent full-file reads of `/api/full` and `/api/info`.
/// The permit travels into the blocking job, so a client that disconnects does not free a slot while the read still runs.
static HEAVY_READS: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(2)));

/// The photo at full resolution (zoom 100 %), read from the original on demand.
async fn get_full(State(st): State<AppState>, UrlPath(id): UrlPath<i64>) -> Response {
    let db = st.db.clone();
    // whole RAW files are read here: at most two at a time, however fast the user pages through photos
    let Ok(permit) = HEAVY_READS.clone().acquire_owned().await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let r = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let (path, _) = photo_paths(&db, id).ok_or_else(|| "no such photo".to_string())?;
        crate::info::full_jpeg(&path)
    })
    .await;
    match r {
        Ok(Ok(bytes)) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "private, max-age=300"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(e)) if e == "no such photo" => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, e).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// EXIF details for the inspector. A photo without EXIF gives an empty object, not an error.
async fn get_info(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let permit = HEAVY_READS.clone().acquire_owned().await.map_err(internal)?;
    let out = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let (path, raw) = photo_paths(&db, id)?;
        let info = crate::info::exif_info(&path)
            .or_else(|e| raw.as_deref().map(crate::info::exif_info).unwrap_or(Err(e)));
        Some(info.unwrap_or_else(|_| json!({})))
    })
    .await
    .map_err(internal)?;
    out.map(Json)
        .ok_or((StatusCode::NOT_FOUND, "no such photo".into()))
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
    let change = crate::marks::Change {
        id: b.photo_id,
        rating: Some(b.rating),
        label: None,
        pick: None,
    };
    let d = tokio::task::spawn_blocking(move || {
        let mut c = db.lock().unwrap();
        crate::marks::apply(&mut c, &[change])
    })
    .await
    .map_err(internal)?
    .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let Some(d) = d.into_iter().next() else {
        return Err((StatusCode::NOT_FOUND, "no such photo".into()));
    };
    if d.before.rating != d.after.rating {
        let fields = crate::xmp::Fields { rating: true, label: false };
        let _ = st.xmp_tx.send((b.photo_id, fields));
    }
    Ok(Json(json!({"photo_id": b.photo_id, "rating": d.after.rating})))
}

#[derive(Deserialize)]
struct MarkBody {
    changes: Vec<crate::marks::Change>,
}

/// Batch change of ratings, labels and picks; returns the state before and after each photo (for undo).
async fn mark(
    State(st): State<AppState>,
    Json(b): Json<MarkBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let db = st.db.clone();
    let deltas = tokio::task::spawn_blocking(move || {
        let mut c = db.lock().unwrap();
        crate::marks::apply(&mut c, &b.changes)
    })
    .await
    .map_err(internal)?
    .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    // only what changed goes to the sidecars (a pick lives in the database alone)
    for d in &deltas {
        let fields = crate::xmp::Fields {
            rating: d.before.rating != d.after.rating,
            label: d.before.label != d.after.label,
        };
        if fields.any() {
            let _ = st.xmp_tx.send((d.id, fields));
        }
    }
    Ok(Json(json!({ "deltas": deltas })))
}

#[derive(Deserialize)]
struct ExportBody {
    dir_id: i64,
    /// "move_rejected" | "copy_picks"
    action: String,
    /// copy_picks: photos with at least this many stars (none: the rating does not count)
    min_rating: Option<i64>,
    /// copy_picks: also the photos marked as a pick
    #[serde(default)]
    include_picked: bool,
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
    // cleared when the blocking work ends, also when the client disconnects and this handler is dropped
    let scan_guard = guard.then(|| ScanGuard(st.scanning.clone()));
    let r = tokio::task::spawn_blocking(move || {
        let _scan_guard = scan_guard;
        let c = db.lock().unwrap();
        match b.action.as_str() {
            "move_rejected" => crate::export::move_rejected(&c, b.dir_id, b.dry_run, &b.dest),
            _ => crate::export::copy_picks(
                &c,
                b.dir_id,
                b.min_rating,
                b.include_picked,
                b.dry_run,
                &b.dest,
            ),
        }
    })
    .await;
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
struct SensitivityBody {
    level: String,
}

/// Sets how strict the flags are (gentle / balanced / strict) and recomputes them for every folder from the stored
/// measurements: no photo is decoded and no face is analysed again.
async fn set_sensitivity(
    State(st): State<AppState>,
    Json(b): Json<SensitivityBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let level = crate::exposure::Level::parse(&b.level)
        .ok_or((StatusCode::BAD_REQUEST, "level must be gentle, balanced or strict".to_string()))?;
    let db = st.db.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut c = db.lock().unwrap();
        crate::exposure::save_level(&c, level).map_err(|e| e.to_string())?;
        let dirs: Vec<i64> = {
            let mut q = c.prepare("SELECT id FROM dirs ORDER BY id").map_err(|e| e.to_string())?;
            let rows = q.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
        };
        for d in dirs {
            crate::rank::rank_dir(&mut c, d).map_err(|e| {
                format!("the level was saved, but re-ranking folder {d} failed ({e}); choose it again to retry")
            })?;
        }
        Ok(())
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    Ok(Json(json!({"sensitivity": level.name()})))
}

#[derive(Deserialize)]
struct LsQuery {
    path: Option<String>,
}

/// The path itself when it is a folder, otherwise the closest folder above it that still exists
/// (None: not even the drive is there, or the path is relative junk).
fn nearest_dir(p: &std::path::Path) -> Option<PathBuf> {
    p.ancestors()
        .find(|a| !a.as_os_str().is_empty() && a.is_dir())
        .map(|a| a.to_path_buf())
}

/// Folder browser for the UI: subfolders of the given path (without a path: drives and shortcuts to common places).
/// A path that is gone (a deleted folder, an unplugged card) gives the closest folder that still exists, or the drives,
/// plus `missing` with the path that was asked for: the browser opens at the last folder and must never be a dead end.
async fn ls(Query(q): Query<LsQuery>) -> Result<Json<Value>, (StatusCode, String)> {
    tokio::task::spawn_blocking(move || -> Result<Value, (StatusCode, String)> {
        let path = q.path.unwrap_or_default();
        let path = path.trim();
        let dir = nearest_dir(std::path::Path::new(path));
        let missing = (!path.is_empty() && dir.as_deref() != Some(std::path::Path::new(path))).then_some(path);
        let Some(p) = dir else {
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
            return Ok(json!({"path": "", "parent": null, "dirs": roots, "jpgs": 0, "missing": missing}));
        };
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
        Ok(json!({"path": p.to_string_lossy(), "parent": parent, "dirs": items, "jpgs": jpgs, "missing": missing}))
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
            "SELECT idx, x, y, w, h, landmarks_ok, blink_l, blink_r, smile, sharp_rel, eyes_flag, blur_flag, track,
                    blur_note, blur_type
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
                          "blur_flag": r.get::<_, i64>(11)?, "track": r.get::<_, Option<i64>>(12)?,
                          "blur_note": r.get::<_, i64>(13)?, "blur_type": r.get::<_, i64>(14)?}))
            })?
            .collect::<rusqlite::Result<_>>()?;
        // composition (worker/compo.py): rules, score, subject, horizon, m5; null when not analysed with the models
        let compo: Option<String> = c
            .query_row("SELECT compo FROM photos WHERE id=?1", params![id], |r| r.get(0))
            .optional()?
            .flatten();
        let compo: Value = compo
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        Ok(json!({"photo_id": id, "faces": faces, "compo": compo}))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_dir_climbs_out_of_a_deleted_folder() {
        let base = std::env::temp_dir().join(format!("restcull_nearest_{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("a.jpg"), b"x").unwrap();
        assert_eq!(nearest_dir(&base).as_deref(), Some(base.as_path())); // still there: unchanged
        assert_eq!(nearest_dir(&base.join("gone")).as_deref(), Some(base.as_path()));
        assert_eq!(nearest_dir(&base.join("gone").join("deeper").join("still")).as_deref(), Some(base.as_path()));
        assert_eq!(nearest_dir(&base.join("a.jpg")).as_deref(), Some(base.as_path())); // a file: its folder
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn nearest_dir_gives_up_when_nothing_is_left() {
        assert_eq!(nearest_dir(std::path::Path::new("")), None);
        assert_eq!(nearest_dir(std::path::Path::new("restcull-no-such-folder")), None);
        #[cfg(windows)]
        if let Some(l) = (b'D'..=b'Z').map(|l| format!("{}:\\", l as char)).find(|d| !std::path::Path::new(d).exists()) {
            assert_eq!(nearest_dir(&std::path::Path::new(&l).join("card").join("DCIM")), None); // unplugged drive
        }
    }
}
