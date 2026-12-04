use crate::auth::AuthManager;
use crate::db::queries::{PendingDownloadItem, SyncCheckpoint};
use crate::db::Database;
use crate::error::{redact_sensitive, AppError};
use crate::settings::AppSettings;
use crate::sync::downloader::{build_download_client, download_attachment_atomic};
use crate::vk::client::{extract_users_from_extended, VkApiClient};
use crate::vk::parser::parse_message_value;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, watch, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressEvent {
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartSyncRequest {
    pub peer_ids: Vec<i64>,
    pub enabled_media_types: Vec<String>,
    pub full_rescan: bool,
}

#[derive(Clone)]
pub struct SyncEngine {
    inner: Arc<Mutex<Option<RunningJob>>>,
    last_snapshot: Arc<Mutex<SyncProgressEvent>>,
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
        }
    }

    pub async fn status(&self) -> SyncProgressEvent {
        self.last_snapshot.lock().await.clone()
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

                    match download_attachment_atomic(&client_c, &root_c, &item, max_bytes, &cancel_c).await {
                        Ok(outcome) => {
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
            )
            .await;

        // Always tear down queue, workers, and ticker cleanly on EVERY exit path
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

    #[allow(clippy::too_many_arguments)]
    async fn produce_pages(
        &self,
        app: &AppHandle,
        vk: &VkApiClient,
        db: &Database,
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

            let peer_rec = match vk.resolve_peer(token, peer_id).await {
                Ok(p) => p,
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

            // Re-queue previously pending/failed attachments once (tracked by queued_ids)
            let pending_prev = db.get_pending_attachments(peer_id, &req.enabled_media_types)?;
            for item in pending_prev {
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

            // Phase A: Incremental sync of newest messages from offset=0 down to known_newest
            let mut offset = 0i64;
            let mut hit_known = false;
            loop {
                is_paused_atomic.store(*pause_prod.borrow(), Ordering::Relaxed);
                wait_while_paused(&mut pause_prod, cancel).await;
                if cancel.is_cancelled() {
                    break;
                }

                let page = vk.get_history_page(token, peer_id, offset, 200, None).await?;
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
                    enqueue_batch(
                        db,
                        &parsed_batch,
                        &enabled_set,
                        &mut queued_ids,
                        tx,
                        messages_synced,
                        files_queued,
                        files_skipped,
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

            // Phase B: Continue incomplete backfill downward from oldest_vk_id
            while !fully_backfilled && !cancel.is_cancelled() {
                let Some(cursor_id) = min_seen_id else {
                    break;
                };
                is_paused_atomic.store(*pause_prod.borrow(), Ordering::Relaxed);
                wait_while_paused(&mut pause_prod, cancel).await;
                if cancel.is_cancelled() {
                    break;
                }

                // offset=1 skips cursor_id itself and fetches the next 200 older messages
                let page = vk
                    .get_history_page(token, peer_id, 1, 200, Some(cursor_id))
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
                    enqueue_batch(
                        db,
                        &parsed_batch,
                        &enabled_set,
                        &mut queued_ids,
                        tx,
                        messages_synced,
                        files_queued,
                        files_skipped,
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
}

#[allow(clippy::too_many_arguments)]
async fn enqueue_batch(
    db: &Database,
    batch: &[crate::db::queries::MessageInput],
    enabled_set: &HashSet<String>,
    queued_ids: &mut HashSet<i64>,
    tx: &mpsc::Sender<PendingDownloadItem>,
    messages_synced: &AtomicI64,
    files_queued: &AtomicI64,
    files_skipped: &AtomicI64,
) -> Result<(), AppError> {
    let count = batch.len() as i64;
    let newly_pending = db.upsert_messages_batch(batch)?;
    messages_synced.fetch_add(count, Ordering::Relaxed);

    for p in newly_pending {
        if enabled_set.contains(&p.att_type) {
            if queued_ids.insert(p.attachment_id) {
                files_queued.fetch_add(1, Ordering::Relaxed);
                if tx.send(p).await.is_err() {
                    break;
                }
            }
        } else {
            files_skipped.fetch_add(1, Ordering::Relaxed);
        }
    }
    Ok(())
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
