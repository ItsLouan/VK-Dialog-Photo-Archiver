use crate::auth::AuthManager;
use crate::db::albums::{AlbumPhotoInput, PendingAlbumPhoto};
use crate::db::queries::{PendingDownloadItem, SyncCheckpoint};
use crate::db::Database;
use crate::error::{redact_sensitive, AppError};
use crate::settings::AppSettings;
use crate::sync::downloader::{
    build_download_client, download_album_cover_image, download_album_photo_atomic,
    download_attachment_atomic, download_preview_image, validate_download_url,
};
use crate::sync::heic_conv::{convert_heic_to_jpg_atomic, is_heic_file};
use crate::vk::client::{
    extract_users_from_extended, extract_video_download_target, extract_video_preview_url,
    VideoResolvedTarget, VkApiClient,
};
use crate::vk::parser::{parse_message_value, pick_best_photo};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, watch, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressEvent {
    pub mode: String,
    pub state: String,
    pub current_peer_id: Option<i64>,
    pub current_peer_title: Option<String>,
    pub peer_index: usize,
    pub peer_total: usize,
    pub messages_synced: i64,
    pub files_queued: i64,
    pub files_downloaded: i64,
    pub files_skipped: i64,
    pub files_failed: i64,
    pub bytes_downloaded: u64,
    pub eta_seconds: Option<u64>,
}

impl SyncProgressEvent {
    fn idle() -> Self {
        Self {
            mode: "dialogs".into(),
            state: "idle".into(),
            current_peer_id: None,
            current_peer_title: None,
            peer_index: 0,
            peer_total: 0,
            messages_synced: 0,
            files_queued: 0,
            files_downloaded: 0,
            files_skipped: 0,
            files_failed: 0,
            bytes_downloaded: 0,
            eta_seconds: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncLogEvent {
    pub level: String,
    pub message: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptchaPromptEvent {
    pub sid: String,
    pub img: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartSyncRequest {
    pub peer_ids: Vec<i64>,
    pub enabled_media_types: Vec<String>,
    pub full_rescan: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSyncTarget {
    pub album_id: i64,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub size: i64,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartAlbumSyncRequest {
    pub owner_id: i64,
    pub owner_name: String,
    pub albums: Vec<AlbumSyncTarget>,
    #[serde(default)]
    pub full_rescan: bool,
}

type PendingCaptchaSlot = Arc<Mutex<Option<(String, oneshot::Sender<Option<String>>)>>>;

#[derive(Clone)]
pub struct SyncEngine {
    inner: Arc<Mutex<Option<RunningJob>>>,
    last_snapshot: Arc<Mutex<SyncProgressEvent>>,
    pending_captcha: PendingCaptchaSlot,
}

struct RunningJob {
    cancel: CancellationToken,
    pause_tx: watch::Sender<bool>,
}

impl Default for SyncEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncEngine {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            last_snapshot: Arc::new(Mutex::new(SyncProgressEvent::idle())),
            pending_captcha: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn status(&self) -> SyncProgressEvent {
        self.last_snapshot.lock().await.clone()
    }

    pub async fn submit_captcha(&self, sid: String, key: Option<String>) -> Result<(), AppError> {
        let mut guard = self.pending_captcha.lock().await;
        if let Some((expected_sid, tx)) = guard.take() {
            if expected_sid == sid {
                let _ = tx.send(key.filter(|k| !k.trim().is_empty()));
                return Ok(());
            }
            *guard = Some((expected_sid, tx));
        }
        Err(AppError::Other("Нет ожидающей капчи с таким sid".into()))
    }

    pub async fn pause(&self) -> Result<(), AppError> {
        let guard = self.inner.lock().await;
        if let Some(job) = guard.as_ref() {
            let _ = job.pause_tx.send(true);
            let mut snap = self.last_snapshot.lock().await;
            snap.state = "paused".into();
            Ok(())
        } else {
            Err(AppError::Other("Нет активной синхронизации".into()))
        }
    }

    pub async fn resume(&self) -> Result<(), AppError> {
        let guard = self.inner.lock().await;
        if let Some(job) = guard.as_ref() {
            let _ = job.pause_tx.send(false);
            let mut snap = self.last_snapshot.lock().await;
            snap.state = "running".into();
            Ok(())
        } else {
            Err(AppError::Other("Нет активной синхронизации".into()))
        }
    }

    pub async fn stop(&self) {
        if let Some((_, tx)) = self.pending_captcha.lock().await.take() {
            let _ = tx.send(None);
        }
        let guard = self.inner.lock().await;
        if let Some(job) = guard.as_ref() {
            let _ = job.pause_tx.send(false);
            job.cancel.cancel();
            let mut snap = self.last_snapshot.lock().await;
            snap.state = "stopping".into();
        }
    }

    pub async fn start(
        &self,
        app: AppHandle,
        auth: AuthManager,
        vk: VkApiClient,
        db: Database,
        settings: AppSettings,
        req: StartSyncRequest,
    ) -> Result<(), AppError> {
        if req.peer_ids.is_empty() {
            return Err(AppError::Other("Выберите хотя бы один диалог".into()));
        }
        let token = auth.get_token().await?;
        let current_uid = auth.status().await.user_id;

        {
            let mut guard = self.inner.lock().await;
            if guard.is_some() {
                return Err(AppError::Other("Синхронизация уже выполняется".into()));
            }
            let cancel = CancellationToken::new();
            let (pause_tx, pause_rx) = watch::channel(false);
            *guard = Some(RunningJob {
                cancel: cancel.clone(),
                pause_tx,
            });

            {
                let mut snap = self.last_snapshot.lock().await;
                *snap = SyncProgressEvent::idle();
                snap.mode = "dialogs".into();
                snap.state = "running".into();
                snap.peer_total = req.peer_ids.len();
                let _ = app.emit("sync:progress", snap.clone());
            }

            let engine_ref = self.clone();
            tokio::spawn(async move {
                let res = engine_ref
                    .run_pipeline(
                        &app,
                        &vk,
                        &db,
                        &settings,
                        &token,
                        current_uid,
                        req,
                        cancel.clone(),
                        pause_rx,
                    )
                    .await;

                let final_state = match &res {
                    Ok(()) => {
                        if cancel.is_cancelled() {
                            "stopped"
                        } else {
                            "completed"
                        }
                    }
                    Err(AppError::Cancelled) => {
                        emit_log(&app, "info", "Синхронизация остановлена пользователем.");
                        "stopped"
                    }
                    Err(err) => {
                        emit_log(&app, "error", &err.to_string());
                        "error"
                    }
                };

                let mut guard = engine_ref.inner.lock().await;
                *guard = None;
                let mut snap = engine_ref.last_snapshot.lock().await;
                snap.state = final_state.into();
                snap.eta_seconds = None;
                let _ = app.emit("sync:progress", snap.clone());
            });
        }
        Ok(())
    }

    pub async fn start_albums(
        &self,
        app: AppHandle,
        auth: AuthManager,
        vk: VkApiClient,
        db: Database,
        settings: AppSettings,
        req: StartAlbumSyncRequest,
    ) -> Result<(), AppError> {
        if req.albums.is_empty() {
            return Err(AppError::Other("Выберите хотя бы один фотоальбом".into()));
        }
        let token = auth.get_token().await?;

        {
            let mut guard = self.inner.lock().await;
            if guard.is_some() {
                return Err(AppError::Other("Другая загрузка уже выполняется".into()));
            }
            let cancel = CancellationToken::new();
            let (pause_tx, pause_rx) = watch::channel(false);
            *guard = Some(RunningJob {
                cancel: cancel.clone(),
                pause_tx,
            });

            {
                let mut snap = self.last_snapshot.lock().await;
                *snap = SyncProgressEvent::idle();
                snap.mode = "albums".into();
                snap.state = "running".into();
                snap.peer_total = req.albums.len();
                let _ = app.emit("sync:progress", snap.clone());
            }

            let engine_ref = self.clone();
            tokio::spawn(async move {
                let res = engine_ref
                    .run_albums_pipeline(
                        &app,
                        &vk,
                        &db,
                        &settings,
                        &token,
                        req,
                        cancel.clone(),
                        pause_rx,
                    )
                    .await;

                let final_state = match &res {
                    Ok(()) => {
                        if cancel.is_cancelled() {
                            "stopped"
                        } else {
                            "completed"
                        }
                    }
                    Err(AppError::Cancelled) => {
                        emit_log(&app, "info", "Загрузка альбомов остановлена пользователем.");
                        "stopped"
                    }
                    Err(err) => {
                        emit_log(&app, "error", &err.to_string());
                        "error"
                    }
                };

                let mut guard = engine_ref.inner.lock().await;
                *guard = None;
                let mut snap = engine_ref.last_snapshot.lock().await;
                snap.state = final_state.into();
                snap.eta_seconds = None;
                let _ = app.emit("sync:progress", snap.clone());
            });
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_albums_pipeline(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        db: &Database,
        settings: &AppSettings,
        token: &str,
        req: StartAlbumSyncRequest,
        cancel: CancellationToken,
        mut pause_rx: watch::Receiver<bool>,
    ) -> Result<(), AppError> {
        let download_client = build_download_client()?;
        let max_bytes = settings.max_file_size_mb * 1024 * 1024;
        let archive_root = settings.archive_root.clone();
        let convert_heic = settings.convert_heic_to_jpg;
        let keep_original_heic = settings.keep_original_heic;
        std::fs::create_dir_all(&archive_root)?;

        let photos_indexed = Arc::new(AtomicI64::new(0));
        let files_queued = Arc::new(AtomicI64::new(0));
        let files_downloaded = Arc::new(AtomicI64::new(0));
        let files_skipped = Arc::new(AtomicI64::new(0));
        let files_failed = Arc::new(AtomicI64::new(0));
        let bytes_downloaded = Arc::new(AtomicU64::new(0));
        let is_paused_atomic = Arc::new(AtomicBool::new(false));
        let active_ms = Arc::new(AtomicU64::new(0));

        let (tx, rx) = mpsc::channel::<PendingAlbumPhoto>(64);
        let shared_rx = Arc::new(Mutex::new(rx));

        let worker_count = settings.download_workers.clamp(1, 8);
        let heic_sem = Arc::new(tokio::sync::Semaphore::new(2));
        let mut worker_handles = Vec::with_capacity(worker_count);

        for _ in 0..worker_count {
            let rx_c = shared_rx.clone();
            let client_c = download_client.clone();
            let root_c = archive_root.clone();
            let db_c = db.clone();
            let app_c = app.clone();
            let cancel_c = cancel.clone();
            let mut pause_c = pause_rx.clone();
            let dl_cnt = files_downloaded.clone();
            let fail_cnt = files_failed.clone();
            let bytes_cnt = bytes_downloaded.clone();
            let heic_sem_c = heic_sem.clone();

            worker_handles.push(tokio::spawn(async move {
                loop {
                    wait_while_paused(&mut pause_c, &cancel_c).await;
                    if cancel_c.is_cancelled() {
                        break;
                    }

                    let item_opt = {
                        let mut guard = rx_c.lock().await;
                        tokio::select! {
                            _ = cancel_c.cancelled() => None,
                            res = guard.recv() => res,
                        }
                    };
                    let Some(item) = item_opt else {
                        break;
                    };

                    match download_album_photo_atomic(&client_c, &root_c, &item, max_bytes, &cancel_c).await {
                        Ok(outcome) => {
                            let mut saved_rel = outcome.relative_path.clone();
                            let mut saved_sha = outcome.sha256.clone();
                            let mut saved_size = outcome.size_bytes;

                            if convert_heic {
                                let full_path = root_c.join(&outcome.relative_path);
                                let hdr = read_header_16(&full_path);
                                if is_heic_file(Some(&outcome.ext), None, &hdr) {
                                    let date_opt = (item.date > 0).then_some(item.date);
                                    if let Ok(_permit) = heic_sem_c.acquire().await {
                                        if let Ok(Ok(conv)) = tokio::task::spawn_blocking(move || {
                                            convert_heic_to_jpg_atomic(&full_path, date_opt, keep_original_heic)
                                        })
                                        .await
                                        {
                                            saved_rel = Path::new(&outcome.relative_path)
                                                .with_extension("jpg")
                                                .to_string_lossy()
                                                .replace('\\', "/");
                                            saved_sha = conv.sha256;
                                            saved_size = conv.size_bytes;
                                        }
                                    }
                                }
                            }

                            let _ = db_c.mark_album_photo_downloaded(
                                item.id,
                                &saved_rel,
                                &saved_sha,
                                saved_size,
                            );
                            dl_cnt.fetch_add(1, Ordering::Relaxed);
                            bytes_cnt.fetch_add(saved_size.max(0) as u64, Ordering::Relaxed);
                        }
                        Err(AppError::Cancelled) => break,
                        Err(err) => {
                            let msg = redact_sensitive(&err.to_string());
                            let _ = db_c.mark_album_photo_failed(item.id, &msg);
                            fail_cnt.fetch_add(1, Ordering::Relaxed);
                            emit_log(
                                &app_c,
                                "warn",
                                &format!("Ошибка фото #{}: {msg}", item.photo_id),
                            );
                        }
                    }
                }
            }));
        }

        let stop_ticker = CancellationToken::new();
        let ticker_handle = {
            let stop_t = stop_ticker.clone();
            let cancel_t = cancel.clone();
            let app_t = app.clone();
            let snap_lock = self.last_snapshot.clone();
            let msg_cnt = photos_indexed.clone();
            let q_cnt = files_queued.clone();
            let dl_cnt = files_downloaded.clone();
            let skip_cnt = files_skipped.clone();
            let fail_cnt = files_failed.clone();
            let bytes_cnt = bytes_downloaded.clone();
            let paused_flag = is_paused_atomic.clone();
            let active_ms_c = active_ms.clone();

            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(250));
                let mut last = Instant::now();
                loop {
                    tokio::select! {
                        _ = stop_t.cancelled() => break,
                        _ = cancel_t.cancelled() => break,
                        _ = tick.tick() => {
                            let now = Instant::now();
                            let dt_ms = now.duration_since(last).as_millis() as u64;
                            last = now;
                            if !paused_flag.load(Ordering::Relaxed) {
                                active_ms_c.fetch_add(dt_ms, Ordering::Relaxed);
                            }

                            let downloaded = dl_cnt.load(Ordering::Relaxed);
                            let queued = q_cnt.load(Ordering::Relaxed);
                            let failed = fail_cnt.load(Ordering::Relaxed);
                            let active_secs = active_ms_c.load(Ordering::Relaxed) as f64 / 1000.0;
                            let done_files = downloaded + failed;
                            let remaining_files = (queued - done_files).max(0);
                            let eta_seconds = if downloaded > 2 && remaining_files > 0 && active_secs > 1.0 {
                                let rate = downloaded as f64 / active_secs;
                                if rate > 0.01 {
                                    Some((remaining_files as f64 / rate) as u64)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };

                            let mut snap = snap_lock.lock().await;
                            snap.messages_synced = msg_cnt.load(Ordering::Relaxed);
                            snap.files_queued = queued;
                            snap.files_downloaded = downloaded;
                            snap.files_skipped = skip_cnt.load(Ordering::Relaxed);
                            snap.files_failed = failed;
                            snap.bytes_downloaded = bytes_cnt.load(Ordering::Relaxed);
                            snap.eta_seconds = eta_seconds;
                            let _ = app_t.emit("sync:progress", snap.clone());
                        }
                    }
                }
            })
        };

        let mut produce_err: Option<AppError> = None;
        let mut queued_ids: HashSet<i64> = HashSet::new();

        'albums_loop: for (idx, album) in req.albums.iter().enumerate() {
            if cancel.is_cancelled() {
                break;
            }
            {
                let mut snap = self.last_snapshot.lock().await;
                snap.current_peer_id = Some(album.album_id);
                snap.current_peer_title = Some(album.title.clone());
                snap.peer_index = idx + 1;
                let _ = app.emit("sync:progress", snap.clone());
            }

            emit_log(
                app,
                "info",
                &format!(
                    "Альбом {}/{}: «{}» ({})",
                    idx + 1,
                    req.albums.len(),
                    album.title,
                    req.owner_name
                ),
            );

            if let Err(e) = db.upsert_album(
                req.owner_id,
                album.album_id,
                &req.owner_name,
                &album.title,
                &album.description,
                album.size,
                album.cover_url.as_deref(),
            ) {
                produce_err = Some(e);
                break;
            }

            if let Some(cover_url) = album.cover_url.as_deref() {
                if let Ok(cover_rel) = download_album_cover_image(
                    &download_client,
                    &archive_root,
                    req.owner_id,
                    album.album_id,
                    cover_url,
                    &cancel,
                )
                .await
                {
                    let _ = db.mark_album_cover(req.owner_id, album.album_id, &cover_rel);
                }
            }

            let mut offset = 0i64;
            let page_size = 200i64;
            loop {
                if *pause_rx.borrow() {
                    is_paused_atomic.store(true, Ordering::Relaxed);
                    wait_while_paused(&mut pause_rx, &cancel).await;
                    is_paused_atomic.store(false, Ordering::Relaxed);
                }
                if cancel.is_cancelled() {
                    break 'albums_loop;
                }

                let page = match self
                    .get_album_photos_with_captcha(
                        app,
                        vk,
                        token,
                        req.owner_id,
                        album.album_id,
                        offset,
                        page_size,
                        &cancel,
                    )
                    .await
                {
                    Ok(p) => p,
                    Err(e) => {
                        produce_err = Some(e);
                        break 'albums_loop;
                    }
                };

                let total_count = page.get("count").and_then(|v| v.as_i64()).unwrap_or(0);
                let arr = page
                    .get("items")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();

                if arr.is_empty() {
                    break;
                }

                let mut batch = Vec::with_capacity(arr.len());
                for photo_val in &arr {
                    let Some(photo_id) = photo_val.get("id").and_then(|v| v.as_i64()) else {
                        continue;
                    };
                    let date = photo_val.get("date").and_then(|v| v.as_i64()).unwrap_or(0);
                    let text = photo_val
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let (url, width, height) = pick_best_photo(photo_val);
                    batch.push(AlbumPhotoInput {
                        owner_id: req.owner_id,
                        album_id: album.album_id,
                        photo_id,
                        date,
                        text,
                        width,
                        height,
                        url,
                    });
                }

                let batch_len = batch.len() as i64;
                let batch_pending = match db.upsert_album_photos_batch(&batch, req.full_rescan) {
                    Ok(p) => p,
                    Err(e) => {
                        produce_err = Some(e);
                        break 'albums_loop;
                    }
                };
                photos_indexed.fetch_add(batch_len, Ordering::Relaxed);

                let pending_count = batch_pending.len() as i64;
                if batch_len > pending_count {
                    files_skipped.fetch_add(batch_len - pending_count, Ordering::Relaxed);
                }
                for p in batch_pending {
                    if queued_ids.insert(p.id) {
                        files_queued.fetch_add(1, Ordering::Relaxed);
                        if tx.send(p).await.is_err() {
                            break 'albums_loop;
                        }
                    }
                }

                offset += arr.len() as i64;
                if offset >= total_count || (arr.len() as i64) < page_size {
                    break;
                }
            }

            let _ = db.mark_album_synced(req.owner_id, album.album_id);
        }

        drop(tx);
        for h in worker_handles {
            let _ = h.await;
        }
        stop_ticker.cancel();
        let _ = ticker_handle.await;

        if let Some(err) = produce_err {
            return Err(err);
        }
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }

        emit_log(
            app,
            "info",
            &format!(
                "Альбомы сохранены: скачано фото {}, пропущено {}, ошибок {}",
                files_downloaded.load(Ordering::Relaxed),
                files_skipped.load(Ordering::Relaxed),
                files_failed.load(Ordering::Relaxed)
            ),
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn get_album_photos_with_captcha(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        token: &str,
        owner_id: i64,
        album_id: i64,
        offset: i64,
        count: i64,
        cancel: &CancellationToken,
    ) -> Result<Value, AppError> {
        let mut captcha_ans: Option<(String, String)> = None;
        for _ in 0..3 {
            let cap_ref = captcha_ans.as_ref().map(|(s, k)| (s.as_str(), k.as_str()));
            match vk
                .get_album_photos_page_with_captcha(token, owner_id, album_id, offset, count, cap_ref)
                .await
            {
                Ok(v) => return Ok(v),
                Err(AppError::VkApi {
                    code: 14,
                    captcha_sid: Some(sid),
                    captcha_img: Some(img),
                    ..
                }) => {
                    if let Some(key) = self.prompt_captcha(app, sid.clone(), img, cancel).await? {
                        captcha_ans = Some((sid, key));
                    } else {
                        return Err(AppError::Cancelled);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(AppError::Other("Превышено число попыток ввода капчи".into()))
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_pipeline(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        db: &Database,
        settings: &AppSettings,
        token: &str,
        current_uid: Option<i64>,
        req: StartSyncRequest,
        cancel: CancellationToken,
        pause_rx: watch::Receiver<bool>,
    ) -> Result<(), AppError> {
        let download_client = build_download_client()?;
        let max_bytes = settings.max_file_size_mb * 1024 * 1024;
        let archive_root = settings.archive_root.clone();
        let convert_heic = settings.convert_heic_to_jpg;
        let keep_original_heic = settings.keep_original_heic;
        std::fs::create_dir_all(&archive_root)?;

        let messages_synced = Arc::new(AtomicI64::new(0));
        let files_queued = Arc::new(AtomicI64::new(0));
        let files_downloaded = Arc::new(AtomicI64::new(0));
        let files_skipped = Arc::new(AtomicI64::new(0));
        let files_failed = Arc::new(AtomicI64::new(0));
        let bytes_downloaded = Arc::new(AtomicU64::new(0));
        let is_paused_atomic = Arc::new(AtomicBool::new(false));
        let active_ms = Arc::new(AtomicU64::new(0));

        let (tx, rx) = mpsc::channel::<PendingDownloadItem>(64);
        let shared_rx = Arc::new(Mutex::new(rx));

        let worker_count = settings.download_workers.clamp(1, 8);
        let heic_sem = Arc::new(tokio::sync::Semaphore::new(2));
        let mut worker_handles = Vec::with_capacity(worker_count);

        for _ in 0..worker_count {
            let rx_c = shared_rx.clone();
            let client_c = download_client.clone();
            let root_c = archive_root.clone();
            let db_c = db.clone();
            let app_c = app.clone();
            let cancel_c = cancel.clone();
            let mut pause_c = pause_rx.clone();
            let dl_cnt = files_downloaded.clone();
            let fail_cnt = files_failed.clone();
            let bytes_cnt = bytes_downloaded.clone();
            let heic_sem_c = heic_sem.clone();

            worker_handles.push(tokio::spawn(async move {
                loop {
                    wait_while_paused(&mut pause_c, &cancel_c).await;
                    if cancel_c.is_cancelled() {
                        break;
                    }

                    let item_opt = {
                        let mut guard = rx_c.lock().await;
                        tokio::select! {
                            _ = cancel_c.cancelled() => None,
                            res = guard.recv() => res,
                        }
                    };

                    let Some(item) = item_opt else {
                        break;
                    };

                    if item.att_type == "video" {
                        if let Some(preview_url) = extract_preview_from_meta(item.metadata_json.as_deref()) {
                            if let Ok(prev_rel) = download_preview_image(
                                &client_c,
                                &root_c,
                                item.peer_id,
                                item.attachment_id,
                                &preview_url,
                                &cancel_c,
                            )
                            .await
                            {
                                let _ = db_c.mark_attachment_preview(item.attachment_id, &prev_rel);
                            }
                        }
                    }

                    match download_attachment_atomic(&client_c, &root_c, &item, max_bytes, &cancel_c).await {
                        Ok(outcome) => {
                            let mut handled_as_heic = false;
                            if convert_heic && item.att_type == "doc" {
                                let full_path = root_c.join(&outcome.relative_path);
                                let hdr = read_header_16(&full_path);
                                if is_heic_file(Some(&outcome.ext), item.title.as_deref(), &hdr) {
                                    let date_opt = item.date;
                                    let conv_res = match heic_sem_c.acquire().await {
                                        Ok(_permit) => {
                                            tokio::task::spawn_blocking(move || {
                                                convert_heic_to_jpg_atomic(&full_path, date_opt, keep_original_heic)
                                            })
                                            .await
                                        }
                                        Err(_) => continue,
                                    };

                                    match conv_res {
                                        Ok(Ok(conv)) => {
                                            let rel_jpg = Path::new(&outcome.relative_path)
                                                .with_extension("jpg")
                                                .to_string_lossy()
                                                .replace('\\', "/");

                                            let meta_val = build_heic_meta(
                                                item.metadata_json.as_deref(),
                                                if keep_original_heic {
                                                    Some(&outcome.relative_path)
                                                } else {
                                                    None
                                                },
                                            );

                                            let _ = db_c.update_attachment_converted_heic(
                                                item.attachment_id,
                                                &rel_jpg,
                                                &conv.sha256,
                                                conv.size_bytes,
                                                conv.width,
                                                conv.height,
                                                &meta_val,
                                            );
                                            dl_cnt.fetch_add(1, Ordering::Relaxed);
                                            bytes_cnt.fetch_add(
                                                conv.size_bytes.max(0) as u64,
                                                Ordering::Relaxed,
                                            );
                                            handled_as_heic = true;
                                        }
                                        Ok(Err(e)) => {
                                            emit_log(
                                                &app_c,
                                                "warn",
                                                &format!(
                                                    "Не удалось конвертировать HEIC #{}: {e} (сохранён оригинал)",
                                                    item.attachment_id
                                                ),
                                            );
                                        }
                                        Err(e) => {
                                            emit_log(
                                                &app_c,
                                                "warn",
                                                &format!("Ошибка задачи HEIC #{}: {e}", item.attachment_id),
                                            );
                                        }
                                    }
                                }
                            }

                            if !handled_as_heic {
                                let _ = db_c.mark_attachment_downloaded(
                                    item.attachment_id,
                                    &outcome.relative_path,
                                    &outcome.sha256,
                                    outcome.size_bytes,
                                    Some(&outcome.ext),
                                    outcome.mime_type.as_deref(),
                                );
                                dl_cnt.fetch_add(1, Ordering::Relaxed);
                                bytes_cnt.fetch_add(outcome.size_bytes.max(0) as u64, Ordering::Relaxed);
                            }
                        }
                        Err(AppError::Cancelled) => {
                            break;
                        }
                        Err(err) => {
                            let msg = redact_sensitive(&err.to_string());
                            let _ = db_c.mark_attachment_failed(item.attachment_id, &msg);
                            fail_cnt.fetch_add(1, Ordering::Relaxed);
                            emit_log(
                                &app_c,
                                "warn",
                                &format!("Ошибка вложения #{}: {msg}", item.attachment_id),
                            );
                        }
                    }
                }
            }));
        }

        let stop_ticker = CancellationToken::new();
        let ticker_handle = {
            let stop_t = stop_ticker.clone();
            let cancel_t = cancel.clone();
            let app_t = app.clone();
            let snap_lock = self.last_snapshot.clone();
            let msg_cnt = messages_synced.clone();
            let q_cnt = files_queued.clone();
            let dl_cnt = files_downloaded.clone();
            let skip_cnt = files_skipped.clone();
            let fail_cnt = files_failed.clone();
            let bytes_cnt = bytes_downloaded.clone();
            let paused_flag = is_paused_atomic.clone();
            let active_ms_c = active_ms.clone();

            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(250));
                let mut last = Instant::now();
                loop {
                    tokio::select! {
                        _ = stop_t.cancelled() => break,
                        _ = cancel_t.cancelled() => break,
                        _ = tick.tick() => {
                            let now = Instant::now();
                            let dt_ms = now.duration_since(last).as_millis() as u64;
                            last = now;
                            if !paused_flag.load(Ordering::Relaxed) {
                                active_ms_c.fetch_add(dt_ms, Ordering::Relaxed);
                            }

                            let downloaded = dl_cnt.load(Ordering::Relaxed);
                            let queued = q_cnt.load(Ordering::Relaxed);
                            let failed = fail_cnt.load(Ordering::Relaxed);
                            let active_secs = active_ms_c.load(Ordering::Relaxed) as f64 / 1000.0;
                            let done_files = downloaded + failed;
                            let remaining_files = (queued - done_files).max(0);
                            let eta_seconds = if downloaded > 2 && remaining_files > 0 && active_secs > 1.0 {
                                let rate = downloaded as f64 / active_secs;
                                if rate > 0.01 {
                                    Some((remaining_files as f64 / rate) as u64)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };

                            let mut snap = snap_lock.lock().await;
                            snap.messages_synced = msg_cnt.load(Ordering::Relaxed);
                            snap.files_queued = queued;
                            snap.files_downloaded = downloaded;
                            snap.files_skipped = skip_cnt.load(Ordering::Relaxed);
                            snap.files_failed = failed;
                            snap.bytes_downloaded = bytes_cnt.load(Ordering::Relaxed);
                            snap.eta_seconds = eta_seconds;
                            let _ = app_t.emit("sync:progress", snap.clone());
                        }
                    }
                }
            })
        };

        let produce_res = self
            .produce_pages(
                app,
                vk,
                db,
                &download_client,
                &archive_root,
                token,
                current_uid,
                &req,
                &cancel,
                &pause_rx,
                &is_paused_atomic,
                &tx,
                &messages_synced,
                &files_queued,
                &files_skipped,
                &files_failed,
            )
            .await;

        drop(tx);
        for h in worker_handles {
            let _ = h.await;
        }
        stop_ticker.cancel();
        let _ = ticker_handle.await;

        produce_res?;

        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }

        emit_log(
            app,
            "info",
            &format!(
                "Синхронизация завершена: сообщений {}, скачано {}, ошибок {}",
                messages_synced.load(Ordering::Relaxed),
                files_downloaded.load(Ordering::Relaxed),
                files_failed.load(Ordering::Relaxed)
            ),
        );
        Ok(())
    }

    async fn prompt_captcha(
        &self,
        app: &AppHandle,
        sid: String,
        img: String,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, AppError> {
        let valid_img = validate_download_url(&img)?.to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.pending_captcha.lock().await;
            *guard = Some((sid.clone(), tx));
        }
        let _ = app.emit("sync:captcha", CaptchaPromptEvent { sid: sid.clone(), img: valid_img });
        emit_log(app, "warn", "VK запросил ввод капчи. Ожидаю ответ пользователя...");

        let res = tokio::select! {
            _ = cancel.cancelled() => None,
            ans = rx => ans.unwrap_or(None),
        };
        let _ = self.pending_captcha.lock().await.take();
        Ok(res)
    }

    async fn resolve_peer_with_captcha(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        token: &str,
        peer_id: i64,
        cancel: &CancellationToken,
    ) -> Result<crate::db::queries::PeerRecord, AppError> {
        let mut captcha_ans: Option<(String, String)> = None;
        for _ in 0..3 {
            let cap_ref = captcha_ans
                .as_ref()
                .map(|(s, k)| (s.as_str(), k.as_str()));
            match vk.resolve_peer_with_captcha(token, peer_id, cap_ref).await {
                Ok(v) => return Ok(v),
                Err(AppError::VkApi {
                    code: 14,
                    captcha_sid: Some(sid),
                    captcha_img: Some(img),
                    ..
                }) => {
                    if let Some(key) = self.prompt_captcha(app, sid.clone(), img, cancel).await? {
                        captcha_ans = Some((sid, key));
                    } else {
                        return Err(AppError::Cancelled);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(AppError::Other("Превышено число попыток ввода капчи".into()))
    }

    #[allow(clippy::too_many_arguments)]
    async fn get_history_with_captcha(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        token: &str,
        peer_id: i64,
        offset: i64,
        count: i64,
        start_message_id: Option<i64>,
        cancel: &CancellationToken,
    ) -> Result<Value, AppError> {
        let mut captcha_ans: Option<(String, String)> = None;
        for _ in 0..3 {
            let cap_ref = captcha_ans
                .as_ref()
                .map(|(s, k)| (s.as_str(), k.as_str()));
            match vk
                .get_history_page_with_captcha(
                    token,
                    peer_id,
                    offset,
                    count,
                    start_message_id,
                    cap_ref,
                )
                .await
            {
                Ok(v) => return Ok(v),
                Err(AppError::VkApi {
                    code: 14,
                    captcha_sid: Some(sid),
                    captcha_img: Some(img),
                    ..
                }) => {
                    if let Some(key) = self.prompt_captcha(app, sid.clone(), img, cancel).await? {
                        captcha_ans = Some((sid, key));
                    } else {
                        return Err(AppError::Cancelled);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(AppError::Other("Превышено число попыток ввода капчи".into()))
    }

    #[allow(clippy::too_many_arguments)]
    async fn produce_pages(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        db: &Database,
        download_client: &Client,
        archive_root: &Path,
        token: &str,
        current_uid: Option<i64>,
        req: &StartSyncRequest,
        cancel: &CancellationToken,
        pause_rx: &watch::Receiver<bool>,
        is_paused_atomic: &AtomicBool,
        tx: &mpsc::Sender<PendingDownloadItem>,
        messages_synced: &AtomicI64,
        files_queued: &AtomicI64,
        files_skipped: &AtomicI64,
        files_failed: &AtomicI64,
    ) -> Result<(), AppError> {
        let enabled_set: HashSet<String> = req.enabled_media_types.iter().cloned().collect();
        let mut queued_ids: HashSet<i64> = HashSet::new();
        let peer_total = req.peer_ids.len();
        let mut pause_prod = pause_rx.clone();

        for (idx, &peer_id) in req.peer_ids.iter().enumerate() {
            is_paused_atomic.store(*pause_prod.borrow(), Ordering::Relaxed);
            wait_while_paused(&mut pause_prod, cancel).await;
            if cancel.is_cancelled() {
                break;
            }

            let peer_rec = match self
                .resolve_peer_with_captcha(app, vk, token, peer_id, cancel)
                .await
            {
                Ok(p) => p,
                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                Err(e) => {
                    emit_log(app, "error", &format!("peer_id={peer_id}: {e}"));
                    continue;
                }
            };
            let peer_title = peer_rec.title.clone();
            db.upsert_peer(&peer_rec)?;

            {
                let mut snap = self.last_snapshot.lock().await;
                snap.state = "running".into();
                snap.current_peer_id = Some(peer_id);
                snap.current_peer_title = Some(peer_title.clone());
                snap.peer_index = idx + 1;
                snap.peer_total = peer_total;
                let _ = app.emit("sync:progress", snap.clone());
            }

            emit_log(
                app,
                "info",
                &format!("Синхронизация диалога «{peer_title}» (peer_id={peer_id})..."),
            );

            let pending_prev = db.get_pending_attachments(peer_id, &req.enabled_media_types)?;
            self.resolve_and_enqueue_items(
                app,
                vk,
                db,
                download_client,
                archive_root,
                token,
                pending_prev,
                &enabled_set,
                &mut queued_ids,
                tx,
                files_queued,
                files_skipped,
                files_failed,
                cancel,
            )
            .await?;

            let checkpoint = db.get_checkpoint(peer_id)?;
            let known_newest = if req.full_rescan {
                None
            } else {
                checkpoint.as_ref().and_then(|c| c.newest_vk_id)
            };
            let mut max_seen_id: Option<i64> = checkpoint.as_ref().and_then(|c| c.newest_vk_id);
            let mut min_seen_id: Option<i64> = checkpoint.as_ref().and_then(|c| c.oldest_vk_id);
            let mut fully_backfilled = if req.full_rescan {
                false
            } else {
                checkpoint.as_ref().is_some_and(|c| c.fully_backfilled)
            };

            let mut offset = 0i64;
            let mut hit_known = false;
            loop {
                is_paused_atomic.store(*pause_prod.borrow(), Ordering::Relaxed);
                wait_while_paused(&mut pause_prod, cancel).await;
                if cancel.is_cancelled() {
                    break;
                }

                let page = self
                    .get_history_with_captcha(app, vk, token, peer_id, offset, 200, None, cancel)
                    .await?;
                let users = extract_users_from_extended(&page);
                db.upsert_users(&users)?;

                let Some(items) = page.get("items").and_then(|v| v.as_array()) else {
                    if !hit_known {
                        fully_backfilled = true;
                    }
                    break;
                };
                if items.is_empty() {
                    if !hit_known {
                        fully_backfilled = true;
                    }
                    break;
                }

                let mut parsed_batch = Vec::with_capacity(items.len());
                for item in items {
                    if let Some(msg) = parse_message_value(peer_id, item, current_uid) {
                        if let Some(kn) = known_newest {
                            if msg.vk_message_id <= kn {
                                hit_known = true;
                                continue;
                            }
                        }
                        max_seen_id = Some(max_seen_id.map_or(msg.vk_message_id, |m| m.max(msg.vk_message_id)));
                        min_seen_id = Some(min_seen_id.map_or(msg.vk_message_id, |m| m.min(msg.vk_message_id)));
                        parsed_batch.push(msg);
                    }
                }

                if !parsed_batch.is_empty() {
                    let count = parsed_batch.len() as i64;
                    let newly_pending = db.upsert_messages_batch(&parsed_batch)?;
                    messages_synced.fetch_add(count, Ordering::Relaxed);
                    self.resolve_and_enqueue_items(
                        app,
                        vk,
                        db,
                        download_client,
                        archive_root,
                        token,
                        newly_pending,
                        &enabled_set,
                        &mut queued_ids,
                        tx,
                        files_queued,
                        files_skipped,
                        files_failed,
                        cancel,
                    )
                    .await?;
                }

                let end_reached = items.len() < 200 && !hit_known;
                if end_reached {
                    fully_backfilled = true;
                }
                db.save_checkpoint(&SyncCheckpoint {
                    peer_id,
                    newest_vk_id: max_seen_id,
                    oldest_vk_id: min_seen_id,
                    fully_backfilled,
                    updated_at: chrono::Utc::now().timestamp(),
                })?;

                if hit_known || items.len() < 200 {
                    break;
                }
                offset += items.len() as i64;
            }

            while !fully_backfilled && !cancel.is_cancelled() {
                let Some(cursor_id) = min_seen_id else {
                    break;
                };
                is_paused_atomic.store(*pause_prod.borrow(), Ordering::Relaxed);
                wait_while_paused(&mut pause_prod, cancel).await;
                if cancel.is_cancelled() {
                    break;
                }

                let page = self
                    .get_history_with_captcha(
                        app,
                        vk,
                        token,
                        peer_id,
                        1,
                        200,
                        Some(cursor_id),
                        cancel,
                    )
                    .await?;
                let users = extract_users_from_extended(&page);
                db.upsert_users(&users)?;

                let Some(items) = page.get("items").and_then(|v| v.as_array()) else {
                    fully_backfilled = true;
                    break;
                };
                if items.is_empty() {
                    fully_backfilled = true;
                    break;
                }

                let mut parsed_batch = Vec::with_capacity(items.len());
                for item in items {
                    if let Some(msg) = parse_message_value(peer_id, item, current_uid) {
                        min_seen_id = Some(min_seen_id.map_or(msg.vk_message_id, |m| m.min(msg.vk_message_id)));
                        parsed_batch.push(msg);
                    }
                }

                if !parsed_batch.is_empty() {
                    let count = parsed_batch.len() as i64;
                    let newly_pending = db.upsert_messages_batch(&parsed_batch)?;
                    messages_synced.fetch_add(count, Ordering::Relaxed);
                    self.resolve_and_enqueue_items(
                        app,
                        vk,
                        db,
                        download_client,
                        archive_root,
                        token,
                        newly_pending,
                        &enabled_set,
                        &mut queued_ids,
                        tx,
                        files_queued,
                        files_skipped,
                        files_failed,
                        cancel,
                    )
                    .await?;
                }

                if items.len() < 200 {
                    fully_backfilled = true;
                }
                db.save_checkpoint(&SyncCheckpoint {
                    peer_id,
                    newest_vk_id: max_seen_id,
                    oldest_vk_id: min_seen_id,
                    fully_backfilled,
                    updated_at: chrono::Utc::now().timestamp(),
                })?;
            }

            if !cancel.is_cancelled() {
                let mut updated_peer = peer_rec;
                updated_peer.last_synced_at = Some(chrono::Utc::now().timestamp());
                db.upsert_peer(&updated_peer)?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn resolve_and_enqueue_items(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        db: &Database,
        download_client: &Client,
        archive_root: &Path,
        token: &str,
        items: Vec<PendingDownloadItem>,
        enabled_set: &HashSet<String>,
        queued_ids: &mut HashSet<i64>,
        tx: &mpsc::Sender<PendingDownloadItem>,
        files_queued: &AtomicI64,
        files_skipped: &AtomicI64,
        files_failed: &AtomicI64,
        cancel: &CancellationToken,
    ) -> Result<(), AppError> {
        let mut ready_items = Vec::new();
        let mut unresolved_videos = Vec::new();

        for item in items {
            if !enabled_set.contains(&item.att_type) {
                files_skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if item.att_type == "video"
                && item.vk_owner_id.is_some()
                && item.vk_media_id.is_some()
            {
                unresolved_videos.push(item);
            } else {
                ready_items.push(item);
            }
        }

        // Batch-resolve video URLs via video.get (up to 100 per call)
        for chunk in unresolved_videos.chunks(100) {
            if cancel.is_cancelled() {
                break;
            }
            let mut specs = Vec::new();
            for v in chunk {
                if let (Some(oid), Some(vid)) = (v.vk_owner_id, v.vk_media_id) {
                    if let Some(ak) = v.vk_access_key.as_deref().filter(|s| !s.is_empty()) {
                        specs.push(format!("{oid}_{vid}_{ak}"));
                    } else {
                        specs.push(format!("{oid}_{vid}"));
                    }
                }
            }
            let batch_outcome: Result<HashMap<(i64, i64), Value>, String> = if !specs.is_empty() {
                let mut captcha_ans: Option<(String, String)> = None;
                let mut list_res: Option<Result<Vec<Value>, AppError>> = None;
                for _ in 0..3 {
                    let cap_ref = captcha_ans
                        .as_ref()
                        .map(|(s, k)| (s.as_str(), k.as_str()));
                    match vk.get_videos_batch(token, &specs, cap_ref).await {
                        Ok(arr) => {
                            list_res = Some(Ok(arr));
                            break;
                        }
                        Err(AppError::VkApi {
                            code: 14,
                            captcha_sid: Some(sid),
                            captcha_img: Some(img),
                            ..
                        }) => {
                            if let Some(key) =
                                self.prompt_captcha(app, sid.clone(), img, cancel).await?
                            {
                                captcha_ans = Some((sid, key));
                            } else {
                                return Err(AppError::Cancelled);
                            }
                        }
                        Err(e) => {
                            list_res = Some(Err(e));
                            break;
                        }
                    }
                }

                match list_res.unwrap_or_else(|| {
                    Err(AppError::Other("Превышено число попыток ввода капчи".into()))
                }) {
                    Ok(arr) => {
                        let mut map: HashMap<(i64, i64), Value> = HashMap::new();
                        for v in arr {
                            if let (Some(o), Some(id)) = (
                                v.get("owner_id").and_then(|x| x.as_i64()),
                                v.get("id").and_then(|x| x.as_i64()),
                            ) {
                                map.insert((o, id), v);
                            }
                        }
                        Ok(map)
                    }
                    Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                    Err(e) => {
                        let msg = redact_sensitive(&e.to_string());
                        emit_log(app, "warn", &format!("video.get ошибка: {msg}"));
                        Err(msg)
                    }
                }
            } else {
                Ok(HashMap::new())
            };

            let resolved_map = match batch_outcome {
                Ok(m) => m,
                Err(err_msg) => {
                    for item in chunk {
                        let _ = db.mark_attachment_failed(item.attachment_id, &err_msg);
                        files_failed.fetch_add(1, Ordering::Relaxed);
                    }
                    continue;
                }
            };

            for mut item in chunk.iter().cloned() {
                let key = (
                    item.vk_owner_id.unwrap_or(0),
                    item.vk_media_id.unwrap_or(0),
                );
                if let Some(v_val) = resolved_map.get(&key) {
                    let meta_str = v_val.to_string();
                    if let Some(prev_url) = extract_video_preview_url(v_val) {
                        if let Ok(prev_rel) = download_preview_image(
                            download_client,
                            archive_root,
                            item.peer_id,
                            item.attachment_id,
                            &prev_url,
                            cancel,
                        )
                        .await
                        {
                            let _ = db.mark_attachment_preview(item.attachment_id, &prev_rel);
                        }
                    }
                    match extract_video_download_target(v_val) {
                        VideoResolvedTarget::DirectMp4 { url, .. } => {
                            let _ = db.update_attachment_resolved_media(
                                item.attachment_id,
                                Some(&url),
                                Some("mp4"),
                                Some("video/mp4"),
                                "pending",
                                Some(&meta_str),
                            );
                            item.url = Some(url);
                            item.ext = Some("mp4".into());
                            item.metadata_json = Some(meta_str);
                            ready_items.push(item);
                        }
                        VideoResolvedTarget::HlsPlaylist { url } => {
                            let _ = db.update_attachment_resolved_media(
                                item.attachment_id,
                                Some(&url),
                                Some("m3u8"),
                                Some("application/vnd.apple.mpegurl"),
                                "pending",
                                Some(&meta_str),
                            );
                            item.url = Some(url);
                            item.ext = Some("m3u8".into());
                            item.metadata_json = Some(meta_str);
                            ready_items.push(item);
                        }
                        VideoResolvedTarget::ExternalOnly { .. } => {
                            let _ = db.update_attachment_resolved_media(
                                item.attachment_id,
                                None,
                                None,
                                None,
                                "metadata_only",
                                Some(&meta_str),
                            );
                        }
                    }
                } else {
                    let _ = db.update_attachment_resolved_media(
                        item.attachment_id,
                        None,
                        None,
                        None,
                        "metadata_only",
                        None,
                    );
                }
            }
        }

        for item in ready_items {
            if cancel.is_cancelled() {
                break;
            }
            if queued_ids.insert(item.attachment_id) {
                files_queued.fetch_add(1, Ordering::Relaxed);
                if tx.send(item).await.is_err() {
                    break;
                }
            }
        }
        Ok(())
    }
}

fn read_header_16(path: &Path) -> [u8; 16] {
    let mut buf = [0u8; 16];
    if let Ok(mut f) = File::open(path) {
        let _ = f.read(&mut buf);
    }
    buf
}

fn extract_preview_from_meta(meta_json: Option<&str>) -> Option<String> {
    let raw = meta_json?;
    let val: Value = serde_json::from_str(raw).ok()?;
    extract_video_preview_url(&val)
}

fn build_heic_meta(existing_meta: Option<&str>, original_heic_path: Option<&str>) -> String {
    let mut obj = existing_meta
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));
    if let Some(map) = obj.as_object_mut() {
        map.insert("convertedFromHeic".into(), Value::Bool(true));
        if let Some(orig) = original_heic_path {
            map.insert("originalHeicPath".into(), Value::String(orig.to_string()));
        }
    }
    obj.to_string()
}

async fn wait_while_paused(pause_rx: &mut watch::Receiver<bool>, cancel: &CancellationToken) {
    while *pause_rx.borrow() && !cancel.is_cancelled() {
        tokio::select! {
            _ = cancel.cancelled() => break,
            res = pause_rx.changed() => {
                if res.is_err() {
                    break;
                }
            }
        }
    }
}

fn emit_log(app: &AppHandle, level: &str, message: &str) {
    let _ = app.emit(
        "sync:log",
        SyncLogEvent {
            level: level.to_string(),
            message: redact_sensitive(message),
            timestamp: chrono::Utc::now().timestamp(),
        },
    );
}
