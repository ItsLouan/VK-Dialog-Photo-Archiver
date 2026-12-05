use crate::db::Database;
use crate::error::{redact_sensitive, AppError};
use chrono::{DateTime, Utc};
use rusqlite::{params, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRecord {
    pub peer_id: i64,
    pub peer_type: String,
    pub title: String,
    pub photo_url: Option<String>,
    pub last_synced_at: Option<i64>,
    pub message_count: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRecord {
    pub id: i64,
    pub first_name: String,
    pub last_name: String,
    pub screen_name: Option<String>,
    pub photo_url: Option<String>,
    pub is_group: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInput {
    pub att_type: String,
    pub vk_owner_id: Option<i64>,
    pub vk_media_id: Option<i64>,
    #[serde(default)]
    pub vk_access_key: Option<String>,
    pub date: Option<i64>,
    pub title: Option<String>,
    pub ext: Option<String>,
    pub mime_type: Option<String>,
    pub url: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_sec: Option<i64>,
    pub waveform_json: Option<String>,
    pub transcript: Option<String>,
    pub transcript_state: Option<String>,
    pub metadata_json: Option<String>,
    pub download_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageInput {
    pub peer_id: i64,
    pub vk_message_id: i64,
    pub cmid: Option<i64>,
    pub from_id: i64,
    pub date: i64,
    pub body: String,
    pub reply_to_vk_id: Option<i64>,
    pub fwd_json: Option<String>,
    pub is_outgoing: bool,
    pub source: String,
    pub attachments: Vec<AttachmentInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentDto {
    pub id: i64,
    pub message_id: i64,
    pub peer_id: i64,
    pub att_type: String,
    pub vk_owner_id: Option<i64>,
    pub vk_media_id: Option<i64>,
    pub date: Option<i64>,
    pub title: Option<String>,
    pub ext: Option<String>,
    pub mime_type: Option<String>,
    pub local_path: Option<String>,
    pub preview_local_path: Option<String>,
    pub sha256: Option<String>,
    pub size_bytes: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_sec: Option<i64>,
    pub waveform_json: Option<String>,
    pub transcript: Option<String>,
    pub transcript_state: Option<String>,
    pub metadata_json: Option<String>,
    pub download_status: String,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDto {
    pub id: i64,
    pub peer_id: i64,
    pub vk_message_id: i64,
    pub cmid: Option<i64>,
    pub from_id: i64,
    pub sender_name: String,
    pub date: i64,
    pub body: String,
    pub reply_to_vk_id: Option<i64>,
    pub fwd_json: Option<String>,
    pub is_outgoing: bool,
    pub source: String,
    pub attachments: Vec<AttachmentDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDownloadItem {
    pub attachment_id: i64,
    pub message_id: i64,
    pub peer_id: i64,
    pub att_type: String,
    pub vk_owner_id: Option<i64>,
    pub vk_media_id: Option<i64>,
    pub vk_access_key: Option<String>,
    pub date: Option<i64>,
    pub title: Option<String>,
    pub ext: Option<String>,
    pub url: Option<String>,
    pub metadata_json: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub query: String,
    pub peer_id: Option<i64>,
    pub from_id: Option<i64>,
    pub date_from: Option<i64>,
    pub date_to: Option<i64>,
    pub source_kind: Option<String>,
    pub att_type: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHitDto {
    pub message_id: i64,
    pub peer_id: i64,
    pub peer_title: String,
    pub vk_message_id: i64,
    pub from_id: i64,
    pub sender_name: String,
    pub date: i64,
    pub source_kind: String,
    pub snippet: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceMessageItemDto {
    pub attachment_id: i64,
    pub message_id: i64,
    pub peer_id: i64,
    pub peer_title: String,
    pub from_id: i64,
    pub sender_name: String,
    pub date: i64,
    pub duration_sec: Option<i64>,
    pub waveform_json: Option<String>,
    pub transcript: Option<String>,
    pub transcript_state: Option<String>,
    pub local_path: Option<String>,
    pub download_status: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceFilter {
    pub peer_id: Option<i64>,
    pub transcript_filter: Option<String>,
    pub query: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCheckpoint {
    pub peer_id: i64,
    pub newest_vk_id: Option<i64>,
    pub oldest_vk_id: Option<i64>,
    pub fully_backfilled: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub items_exported: usize,
}

fn format_ts(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| ts.to_string())
}

pub fn sanitize_fts_query(raw: &str) -> String {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .map(|part| {
            part.chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>()
        })
        .filter(|s| s.chars().any(|c| c.is_alphanumeric()))
        .map(|s| format!("\"{s}\"*"))
        .collect();
    tokens.join(" ")
}

fn compute_att_key(att: &AttachmentInput, idx: usize) -> String {
    match (att.vk_owner_id, att.vk_media_id) {
        (Some(owner), Some(media)) => format!("{}:{owner}:{media}:{idx}", att.att_type),
        _ => format!("{}:idx:{idx}", att.att_type),
    }
}

impl Database {
    pub fn upsert_peer(&self, peer: &PeerRecord) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO peers (peer_id, peer_type, title, photo_url, last_synced_at, message_count, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(peer_id) DO UPDATE SET
                    peer_type = excluded.peer_type,
                    title = excluded.title,
                    photo_url = COALESCE(excluded.photo_url, peers.photo_url),
                    last_synced_at = COALESCE(excluded.last_synced_at, peers.last_synced_at),
                    updated_at = excluded.updated_at",
                params![
                    peer.peer_id,
                    peer.peer_type,
                    peer.title,
                    peer.photo_url,
                    peer.last_synced_at,
                    peer.message_count,
                    peer.updated_at
                ],
            )?;
            Ok(())
        })
    }

    pub fn upsert_users(&self, users: &[UserRecord]) -> Result<(), AppError> {
        if users.is_empty() {
            return Ok(());
        }
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            {
                let mut stmt = tx.prepare(
                    "INSERT INTO users (id, first_name, last_name, screen_name, photo_url, is_group)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(id) DO UPDATE SET
                        first_name = excluded.first_name,
                        last_name = excluded.last_name,
                        screen_name = COALESCE(excluded.screen_name, users.screen_name),
                        photo_url = COALESCE(excluded.photo_url, users.photo_url),
                        is_group = excluded.is_group",
                )?;
                for u in users {
                    stmt.execute(params![
                        u.id,
                        u.first_name,
                        u.last_name,
                        u.screen_name,
                        u.photo_url,
                        if u.is_group { 1 } else { 0 }
                    ])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn upsert_messages_batch(
        &self,
        messages: &[MessageInput],
    ) -> Result<Vec<PendingDownloadItem>, AppError> {
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut pending_items = Vec::new();
            let mut affected_peers = std::collections::HashSet::new();

            for msg in messages {
                affected_peers.insert(msg.peer_id);
                tx.execute(
                    "INSERT INTO messages (peer_id, vk_message_id, cmid, from_id, date, body, reply_to_vk_id, fwd_json, is_outgoing, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(peer_id, vk_message_id) DO UPDATE SET
                        cmid = COALESCE(excluded.cmid, messages.cmid),
                        body = CASE WHEN length(excluded.body) > 0 THEN excluded.body ELSE messages.body END,
                        fwd_json = COALESCE(excluded.fwd_json, messages.fwd_json)",
                    params![
                        msg.peer_id,
                        msg.vk_message_id,
                        msg.cmid,
                        msg.from_id,
                        msg.date,
                        msg.body,
                        msg.reply_to_vk_id,
                        msg.fwd_json,
                        if msg.is_outgoing { 1 } else { 0 },
                        msg.source,
                    ],
                )?;

                let message_id: i64 = tx.query_row(
                    "SELECT id FROM messages WHERE peer_id = ?1 AND vk_message_id = ?2",
                    params![msg.peer_id, msg.vk_message_id],
                    |row| row.get(0),
                )?;

                tx.execute(
                    "DELETE FROM search_index WHERE message_id = ?1",
                    params![message_id],
                )?;
                if !msg.body.trim().is_empty() {
                    tx.execute(
                        "INSERT INTO search_index (message_id, peer_id, source_kind, content)
                         VALUES (?1, ?2, 'message', ?3)",
                        params![message_id, msg.peer_id, msg.body],
                    )?;
                }

                for (idx, att) in msg.attachments.iter().enumerate() {
                    let att_key = compute_att_key(att, idx);
                    tx.execute(
                        "INSERT INTO attachments (
                            message_id, peer_id, att_key, att_type, vk_owner_id, vk_media_id, vk_access_key, date,
                            title, ext, mime_type, url, width, height, duration_sec,
                            waveform_json, transcript, transcript_state, metadata_json, download_status
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
                         ON CONFLICT(message_id, att_key) DO UPDATE SET
                            vk_access_key = COALESCE(excluded.vk_access_key, attachments.vk_access_key),
                            url = COALESCE(excluded.url, attachments.url),
                            transcript = COALESCE(excluded.transcript, attachments.transcript),
                            transcript_state = COALESCE(excluded.transcript_state, attachments.transcript_state),
                            waveform_json = COALESCE(excluded.waveform_json, attachments.waveform_json),
                            metadata_json = COALESCE(excluded.metadata_json, attachments.metadata_json)",
                        params![
                            message_id,
                            msg.peer_id,
                            att_key,
                            att.att_type,
                            att.vk_owner_id,
                            att.vk_media_id,
                            att.vk_access_key,
                            att.date.or(Some(msg.date)),
                            att.title,
                            att.ext,
                            att.mime_type,
                            att.url,
                            att.width,
                            att.height,
                            att.duration_sec,
                            att.waveform_json,
                            att.transcript,
                            att.transcript_state,
                            att.metadata_json,
                            att.download_status,
                        ],
                    )?;

                    if let Some(transcript) = att.transcript.as_deref() {
                        if !transcript.trim().is_empty() {
                            tx.execute(
                                "INSERT INTO search_index (message_id, peer_id, source_kind, content)
                                 VALUES (?1, ?2, 'transcript', ?3)",
                                params![message_id, msg.peer_id, transcript],
                            )?;
                        }
                    }

                    if att.url.is_some() || (att.att_type == "video" && att.download_status == "pending") {
                        let row: Option<(i64, String, Option<String>)> = tx
                            .query_row(
                                "SELECT id, download_status, url FROM attachments
                                 WHERE message_id = ?1 AND att_key = ?2
                                 LIMIT 1",
                                params![message_id, att_key],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                            )
                            .optional()?;

                        if let Some((att_id, status, db_url)) = row {
                            if status == "pending" || status == "failed" {
                                pending_items.push(PendingDownloadItem {
                                    attachment_id: att_id,
                                    message_id,
                                    peer_id: msg.peer_id,
                                    att_type: att.att_type.clone(),
                                    vk_owner_id: att.vk_owner_id,
                                    vk_media_id: att.vk_media_id,
                                    vk_access_key: att.vk_access_key.clone(),
                                    date: att.date.or(Some(msg.date)),
                                    title: att.title.clone(),
                                    ext: att.ext.clone(),
                                    url: db_url.or_else(|| att.url.clone()),
                                    metadata_json: att.metadata_json.clone(),
                                });
                            }
                        }
                    }
                }
            }

            for peer_id in affected_peers {
                tx.execute(
                    "UPDATE peers SET message_count = (SELECT COUNT(*) FROM messages WHERE peer_id = ?1)
                     WHERE peer_id = ?1",
                    params![peer_id],
                )?;
            }

            tx.commit()?;
            Ok(pending_items)
        })
    }

    pub fn mark_attachment_downloaded(
        &self,
        attachment_id: i64,
        local_path: &str,
        sha256: &str,
        size_bytes: i64,
        ext: Option<&str>,
        mime_type: Option<&str>,
    ) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE attachments
                 SET local_path = ?2,
                     sha256 = ?3,
                     size_bytes = ?4,
                     ext = COALESCE(?5, ext),
                     mime_type = COALESCE(?6, mime_type),
                     download_status = 'downloaded',
                     error_message = NULL
                 WHERE id = ?1",
                params![attachment_id, local_path, sha256, size_bytes, ext, mime_type],
            )?;
            Ok(())
        })
    }

    pub fn mark_attachment_failed(&self, attachment_id: i64, error: &str) -> Result<(), AppError> {
        let safe_err = redact_sensitive(error);
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE attachments SET download_status = 'failed', error_message = ?2 WHERE id = ?1",
                params![attachment_id, safe_err],
            )?;
            Ok(())
        })
    }

    pub fn update_attachment_resolved_media(
        &self,
        attachment_id: i64,
        url: Option<&str>,
        ext: Option<&str>,
        mime_type: Option<&str>,
        download_status: &str,
        metadata_json: Option<&str>,
    ) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE attachments
                 SET url = COALESCE(?2, url),
                     ext = COALESCE(?3, ext),
                     mime_type = COALESCE(?4, mime_type),
                     download_status = ?5,
                     metadata_json = COALESCE(?6, metadata_json),
                     error_message = NULL
                 WHERE id = ?1",
                params![attachment_id, url, ext, mime_type, download_status, metadata_json],
            )?;
            Ok(())
        })
    }

    pub fn mark_attachment_preview(
        &self,
        attachment_id: i64,
        preview_local_path: &str,
    ) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE attachments SET preview_local_path = ?2 WHERE id = ?1",
                params![attachment_id, preview_local_path],
            )?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_attachment_converted_heic(
        &self,
        attachment_id: i64,
        local_path: &str,
        sha256: &str,
        size_bytes: i64,
        width: i64,
        height: i64,
        metadata_json: &str,
    ) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE attachments
                 SET local_path = ?2,
                     sha256 = ?3,
                     size_bytes = ?4,
                     ext = 'jpg',
                     mime_type = 'image/jpeg',
                     width = ?5,
                     height = ?6,
                     metadata_json = ?7,
                     download_status = 'downloaded',
                     error_message = NULL
                 WHERE id = ?1",
                params![attachment_id, local_path, sha256, size_bytes, width, height, metadata_json],
            )?;
            Ok(())
        })
    }

    pub fn get_pending_attachments(
        &self,
        peer_id: i64,
        enabled_types: &[String],
    ) -> Result<Vec<PendingDownloadItem>, AppError> {
        if enabled_types.is_empty() {
            return Ok(Vec::new());
        }
        self.with_conn(|conn| {
            let placeholders = vec!["?"; enabled_types.len()].join(",");
            let sql = format!(
                "SELECT id, message_id, peer_id, att_type, vk_owner_id, vk_media_id, vk_access_key, date, title, ext, url, metadata_json
                 FROM attachments
                 WHERE peer_id = ?1
                   AND download_status IN ('pending', 'failed')
                   AND (url IS NOT NULL OR att_type = 'video')
                   AND att_type IN ({placeholders})
                 ORDER BY id ASC"
            );
            let mut stmt = conn.prepare(&sql)?;
            let mut bind_vals: Vec<Value> = Vec::with_capacity(1 + enabled_types.len());
            bind_vals.push(Value::Integer(peer_id));
            for t in enabled_types {
                bind_vals.push(Value::Text(t.clone()));
            }
            let rows = stmt.query_map(rusqlite::params_from_iter(bind_vals), |r| {
                Ok(PendingDownloadItem {
                    attachment_id: r.get(0)?,
                    message_id: r.get(1)?,
                    peer_id: r.get(2)?,
                    att_type: r.get(3)?,
                    vk_owner_id: r.get(4)?,
                    vk_media_id: r.get(5)?,
                    vk_access_key: r.get(6)?,
                    date: r.get(7)?,
                    title: r.get(8)?,
                    ext: r.get(9)?,
                    url: r.get(10)?,
                    metadata_json: r.get(11)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn get_checkpoint(&self, peer_id: i64) -> Result<Option<SyncCheckpoint>, AppError> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT peer_id, newest_vk_id, oldest_vk_id, fully_backfilled, updated_at
                 FROM sync_checkpoints WHERE peer_id = ?1",
                params![peer_id],
                |r| {
                    Ok(SyncCheckpoint {
                        peer_id: r.get(0)?,
                        newest_vk_id: r.get(1)?,
                        oldest_vk_id: r.get(2)?,
                        fully_backfilled: r.get::<_, i64>(3)? != 0,
                        updated_at: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(AppError::from)
        })
    }

    pub fn save_checkpoint(&self, cp: &SyncCheckpoint) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sync_checkpoints (peer_id, newest_vk_id, oldest_vk_id, fully_backfilled, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(peer_id) DO UPDATE SET
                    newest_vk_id = CASE
                        WHEN excluded.newest_vk_id IS NOT NULL AND (sync_checkpoints.newest_vk_id IS NULL OR excluded.newest_vk_id > sync_checkpoints.newest_vk_id)
                        THEN excluded.newest_vk_id ELSE sync_checkpoints.newest_vk_id END,
                    oldest_vk_id = CASE
                        WHEN excluded.oldest_vk_id IS NOT NULL AND (sync_checkpoints.oldest_vk_id IS NULL OR excluded.oldest_vk_id < sync_checkpoints.oldest_vk_id)
                        THEN excluded.oldest_vk_id ELSE sync_checkpoints.oldest_vk_id END,
                    fully_backfilled = MAX(sync_checkpoints.fully_backfilled, excluded.fully_backfilled),
                    updated_at = excluded.updated_at",
                params![
                    cp.peer_id,
                    cp.newest_vk_id,
                    cp.oldest_vk_id,
                    if cp.fully_backfilled { 1 } else { 0 },
                    cp.updated_at
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_peers(&self) -> Result<Vec<PeerRecord>, AppError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT peer_id, peer_type, title, photo_url, last_synced_at, message_count, updated_at
                 FROM peers ORDER BY COALESCE(last_synced_at, updated_at) DESC, peer_id ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(PeerRecord {
                    peer_id: r.get(0)?,
                    peer_type: r.get(1)?,
                    title: r.get(2)?,
                    photo_url: r.get(3)?,
                    last_synced_at: r.get(4)?,
                    message_count: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn get_messages(
        &self,
        peer_id: i64,
        limit: i64,
        offset: i64,
        att_type_filter: Option<&str>,
    ) -> Result<Vec<MessageDto>, AppError> {
        let limit = limit.clamp(1, 500);
        let offset = offset.max(0);

        self.with_conn(|conn| {
            let sql = if att_type_filter.is_some() {
                "SELECT DISTINCT m.id, m.peer_id, m.vk_message_id, m.cmid, m.from_id,
                        COALESCE(NULLIF(TRIM(u.first_name || ' ' || u.last_name), ''), 'id' || m.from_id),
                        m.date, m.body, m.reply_to_vk_id, m.fwd_json, m.is_outgoing, m.source
                 FROM messages m
                 LEFT JOIN users u ON u.id = m.from_id
                 INNER JOIN attachments a ON a.message_id = m.id AND a.att_type = ?2
                 WHERE m.peer_id = ?1
                 ORDER BY m.date DESC, m.vk_message_id DESC
                 LIMIT ?3 OFFSET ?4"
            } else {
                "SELECT m.id, m.peer_id, m.vk_message_id, m.cmid, m.from_id,
                        COALESCE(NULLIF(TRIM(u.first_name || ' ' || u.last_name), ''), 'id' || m.from_id),
                        m.date, m.body, m.reply_to_vk_id, m.fwd_json, m.is_outgoing, m.source
                 FROM messages m
                 LEFT JOIN users u ON u.id = m.from_id
                 WHERE m.peer_id = ?1
                 ORDER BY m.date DESC, m.vk_message_id DESC
                 LIMIT ?2 OFFSET ?3"
            };

            let mut msgs: Vec<MessageDto> = Vec::new();
            {
                let mut stmt = conn.prepare(sql)?;
                let mapper = |r: &rusqlite::Row| -> rusqlite::Result<MessageDto> {
                    Ok(MessageDto {
                        id: r.get(0)?,
                        peer_id: r.get(1)?,
                        vk_message_id: r.get(2)?,
                        cmid: r.get(3)?,
                        from_id: r.get(4)?,
                        sender_name: r.get(5)?,
                        date: r.get(6)?,
                        body: r.get(7)?,
                        reply_to_vk_id: r.get(8)?,
                        fwd_json: r.get(9)?,
                        is_outgoing: r.get::<_, i64>(10)? != 0,
                        source: r.get(11)?,
                        attachments: Vec::new(),
                    })
                };

                if let Some(att_type) = att_type_filter {
                    let rows = stmt.query_map(params![peer_id, att_type, limit, offset], mapper)?;
                    for row in rows {
                        msgs.push(row?);
                    }
                } else {
                    let rows = stmt.query_map(params![peer_id, limit, offset], mapper)?;
                    for row in rows {
                        msgs.push(row?);
                    }
                }
            }

            attach_attachments(conn, &mut msgs)?;
            Ok(msgs)
        })
    }

    pub fn search_fts(&self, q: &SearchQuery) -> Result<Vec<SearchHitDto>, AppError> {
        let fts_expr = sanitize_fts_query(&q.query);
        if fts_expr.is_empty() {
            return Ok(Vec::new());
        }
        let limit = q.limit.unwrap_or(100).clamp(1, 500);
        let offset = q.offset.unwrap_or(0).max(0);

        self.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT s.message_id, m.peer_id, COALESCE(p.title, 'Dialog ' || m.peer_id),
                        m.vk_message_id, m.from_id,
                        COALESCE(NULLIF(TRIM(u.first_name || ' ' || u.last_name), ''), 'id' || m.from_id),
                        m.date, s.source_kind,
                        snippet(search_index, 3, '[[', ']]', '...', 24),
                        m.body
                 FROM search_index s
                 INNER JOIN messages m ON m.id = s.message_id
                 LEFT JOIN peers p ON p.peer_id = m.peer_id
                 LEFT JOIN users u ON u.id = m.from_id
                 WHERE search_index MATCH ?1",
            );
            let mut bind: Vec<Value> = vec![Value::Text(fts_expr)];

            if let Some(peer_id) = q.peer_id {
                bind.push(Value::Integer(peer_id));
                sql.push_str(&format!(" AND m.peer_id = ?{}", bind.len()));
            }
            if let Some(from_id) = q.from_id {
                bind.push(Value::Integer(from_id));
                sql.push_str(&format!(" AND m.from_id = ?{}", bind.len()));
            }
            if let Some(df) = q.date_from {
                bind.push(Value::Integer(df));
                sql.push_str(&format!(" AND m.date >= ?{}", bind.len()));
            }
            if let Some(dt) = q.date_to {
                bind.push(Value::Integer(dt));
                sql.push_str(&format!(" AND m.date <= ?{}", bind.len()));
            }
            if let Some(kind) = q.source_kind.as_deref() {
                if kind == "message" || kind == "transcript" {
                    bind.push(Value::Text(kind.to_string()));
                    sql.push_str(&format!(" AND s.source_kind = ?{}", bind.len()));
                }
            }
            if let Some(att_type) = q.att_type.as_deref() {
                if !att_type.is_empty() && att_type != "all" {
                    bind.push(Value::Text(att_type.to_string()));
                    sql.push_str(&format!(
                        " AND EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.att_type = ?{})",
                        bind.len()
                    ));
                }
            }

            bind.push(Value::Integer(limit));
            let limit_idx = bind.len();
            bind.push(Value::Integer(offset));
            let offset_idx = bind.len();
            sql.push_str(&format!(
                " ORDER BY m.date DESC, m.vk_message_id DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
            ));

            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(bind), |r| {
                Ok(SearchHitDto {
                    message_id: r.get(0)?,
                    peer_id: r.get(1)?,
                    peer_title: r.get(2)?,
                    vk_message_id: r.get(3)?,
                    from_id: r.get(4)?,
                    sender_name: r.get(5)?,
                    date: r.get(6)?,
                    source_kind: r.get(7)?,
                    snippet: r.get(8)?,
                    body: r.get(9)?,
                })
            })?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn list_voice_messages(&self, filter: &VoiceFilter) -> Result<Vec<VoiceMessageItemDto>, AppError> {
        let limit = filter.limit.unwrap_or(200).clamp(1, 5000);
        let offset = filter.offset.unwrap_or(0).max(0);

        self.with_conn(|conn| {
            list_voice_messages_conn(conn, filter, limit, offset)
        })
    }

    pub fn export_voice_transcripts(
        &self,
        peer_id: Option<i64>,
        format: &str,
        output_path: &Path,
    ) -> Result<ExportResult, AppError> {
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let tmp = PathBuf::from(format!("{}.part", output_path.display()));
        let count = self.with_conn(|conn| {
            let file = File::create(&tmp)?;
            let mut writer = BufWriter::new(file);
            let mut exported = 0usize;
            let mut offset = 0i64;
            let batch_size = 1000i64;

            match format {
                "json" => writer.write_all(b"[\n")?,
                "md" => writer.write_all("# Расшифровки голосовых сообщений ВКонтакте\n\n".as_bytes())?,
                _ => {}
            }

            loop {
                let items = list_voice_messages_conn(
                    conn,
                    &VoiceFilter {
                        peer_id,
                        transcript_filter: Some("with_transcript".into()),
                        query: None,
                        limit: Some(batch_size),
                        offset: Some(offset),
                    },
                    batch_size,
                    offset,
                )?;
                if items.is_empty() {
                    break;
                }

                for item in &items {
                    match format {
                        "json" => {
                            if exported > 0 {
                                writer.write_all(b",\n")?;
                            }
                            let line = serde_json::to_string_pretty(item)
                                .map_err(|e| AppError::Other(e.to_string()))?;
                            writer.write_all(line.as_bytes())?;
                        }
                        "md" => {
                            let dur = item.duration_sec.unwrap_or(0);
                            let txt = item.transcript.as_deref().unwrap_or("");
                            writeln!(
                                writer,
                                "## {} — {} ({dur}с) [{}]\n\n{txt}\n\n---\n",
                                item.peer_title,
                                item.sender_name,
                                format_ts(item.date)
                            )?;
                        }
                        _ => {
                            let dur = item.duration_sec.unwrap_or(0);
                            let txt = item.transcript.as_deref().unwrap_or("");
                            writeln!(
                                writer,
                                "[{}] {} | {} ({dur}с): {txt}",
                                format_ts(item.date),
                                item.peer_title,
                                item.sender_name
                            )?;
                        }
                    }
                    exported += 1;
                }

                offset += items.len() as i64;
                if (items.len() as i64) < batch_size {
                    break;
                }
            }

            if format == "json" {
                writer.write_all(b"\n]\n")?;
            }
            writer.flush()?;
            Ok(exported)
        })?;

        fs::rename(&tmp, output_path)?;
        Ok(ExportResult {
            path: output_path.to_string_lossy().into_owned(),
            items_exported: count,
        })
    }

    pub fn export_dialog(
        &self,
        peer_id: i64,
        format: &str,
        output_path: &Path,
    ) -> Result<ExportResult, AppError> {
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = PathBuf::from(format!("{}.part", output_path.display()));

        let exported = self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let peer_title: String = tx
                .query_row(
                    "SELECT title FROM peers WHERE peer_id = ?1",
                    params![peer_id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_else(|| format!("Dialog {peer_id}"));

            let file = File::create(&tmp)?;
            let mut writer = BufWriter::new(file);

            if format == "html" {
                write!(
                    writer,
                    "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\"><title>{}</title>\
                    <style>body{{background:#09090b;color:#fafafa;font-family:system-ui,sans-serif;max-width:860px;margin:0 auto;padding:32px;line-height:1.5}}\
                    h1{{font-size:20px;border-bottom:1px solid #27272a;padding-bottom:12px}} .msg{{border:1px solid #27272a;background:#111113;border-radius:6px;padding:12px;margin:10px 0}}\
                    .meta{{font-family:monospace;font-size:12px;color:#a1a1aa;margin-bottom:6px}} .att{{margin-top:8px;padding:8px;border:1px dashed #3f3f46;font-size:13px;color:#d4d4d8}}</style>\
                    </head><body><h1>{} (peer_id: {peer_id})</h1>",
                    escape_html(&peer_title),
                    escape_html(&peer_title)
                )?;
            } else {
                writer.write_all(b"[\n")?;
            }

            let mut last_date = i64::MIN;
            let mut last_vk_id = i64::MIN;
            let mut total_exported = 0usize;
            let batch_size = 500i64;

            loop {
                let mut batch = Vec::new();
                {
                    let mut stmt = tx.prepare(
                        "SELECT m.id, m.peer_id, m.vk_message_id, m.cmid, m.from_id,
                                COALESCE(NULLIF(TRIM(u.first_name || ' ' || u.last_name), ''), 'id' || m.from_id),
                                m.date, m.body, m.reply_to_vk_id, m.fwd_json, m.is_outgoing, m.source
                         FROM messages m
                         LEFT JOIN users u ON u.id = m.from_id
                         WHERE m.peer_id = ?1
                           AND (m.date > ?2 OR (m.date = ?2 AND m.vk_message_id > ?3))
                         ORDER BY m.date ASC, m.vk_message_id ASC
                         LIMIT ?4",
                    )?;
                    let rows = stmt.query_map(
                        params![peer_id, last_date, last_vk_id, batch_size],
                        |r| {
                            Ok(MessageDto {
                                id: r.get(0)?,
                                peer_id: r.get(1)?,
                                vk_message_id: r.get(2)?,
                                cmid: r.get(3)?,
                                from_id: r.get(4)?,
                                sender_name: r.get(5)?,
                                date: r.get(6)?,
                                body: r.get(7)?,
                                reply_to_vk_id: r.get(8)?,
                                fwd_json: r.get(9)?,
                                is_outgoing: r.get::<_, i64>(10)? != 0,
                                source: r.get(11)?,
                                attachments: Vec::new(),
                            })
                        },
                    )?;
                    for row in rows {
                        batch.push(row?);
                    }
                }

                if batch.is_empty() {
                    break;
                }
                if let Some(last) = batch.last() {
                    last_date = last.date;
                    last_vk_id = last.vk_message_id;
                }

                attach_attachments(&tx, &mut batch)?;

                for m in &batch {
                    if format == "html" {
                        write!(
                            writer,
                            "<div class=\"msg\"><div class=\"meta\">{} &bull; {}</div><div>{}</div>",
                            escape_html(&m.sender_name),
                            format_ts(m.date),
                            escape_html(&m.body).replace('\n', "<br>")
                        )?;
                        for a in &m.attachments {
                            let label = a.title.as_deref().unwrap_or(&a.att_type);
                            let transcript = a
                                .transcript
                                .as_deref()
                                .map(|t| format!("<br><em>Расшифровка: {}</em>", escape_html(t)))
                                .unwrap_or_default();
                            let path = a
                                .local_path
                                .as_deref()
                                .map(|p| format!(" &middot; <code>{}</code>", escape_html(p)))
                                .unwrap_or_default();
                            write!(
                                writer,
                                "<div class=\"att\">[{}] {}{}{}</div>",
                                escape_html(&a.att_type),
                                escape_html(label),
                                path,
                                transcript
                            )?;
                        }
                        writer.write_all(b"</div>")?;
                    } else {
                        if total_exported > 0 {
                            writer.write_all(b",\n")?;
                        }
                        let json_str = serde_json::to_string_pretty(m)
                            .map_err(|e| AppError::Other(e.to_string()))?;
                        writer.write_all(json_str.as_bytes())?;
                    }
                    total_exported += 1;
                }

                if (batch.len() as i64) < batch_size {
                    break;
                }
            }

            if format == "html" {
                writer.write_all(b"</body></html>")?;
            } else {
                writer.write_all(b"\n]\n")?;
            }
            writer.flush()?;
            tx.commit()?;
            Ok(total_exported)
        })?;

        fs::rename(&tmp, output_path)?;
        Ok(ExportResult {
            path: output_path.to_string_lossy().into_owned(),
            items_exported: exported,
        })
    }
}

fn list_voice_messages_conn(
    conn: &Connection,
    filter: &VoiceFilter,
    limit: i64,
    offset: i64,
) -> Result<Vec<VoiceMessageItemDto>, AppError> {
    let mut sql = String::from(
        "SELECT a.id, a.message_id, a.peer_id, COALESCE(p.title, 'Dialog ' || a.peer_id),
                m.from_id, COALESCE(NULLIF(TRIM(u.first_name || ' ' || u.last_name), ''), 'id' || m.from_id),
                COALESCE(a.date, m.date), a.duration_sec, a.waveform_json,
                a.transcript, a.transcript_state, a.local_path, a.download_status
         FROM attachments a
         INNER JOIN messages m ON m.id = a.message_id
         LEFT JOIN peers p ON p.peer_id = a.peer_id
         LEFT JOIN users u ON u.id = m.from_id
         WHERE a.att_type = 'audio_message'",
    );
    let mut bind: Vec<Value> = Vec::new();

    if let Some(peer_id) = filter.peer_id {
        bind.push(Value::Integer(peer_id));
        sql.push_str(&format!(" AND a.peer_id = ?{}", bind.len()));
    }
    if let Some(tf) = filter.transcript_filter.as_deref() {
        match tf {
            "with_transcript" => {
                sql.push_str(" AND a.transcript IS NOT NULL AND length(trim(a.transcript)) > 0")
            }
            "without_transcript" => {
                sql.push_str(" AND (a.transcript IS NULL OR length(trim(a.transcript)) = 0)")
            }
            _ => {}
        }
    }
    if let Some(q) = filter.query.as_deref() {
        let fts_expr = sanitize_fts_query(q);
        if !fts_expr.is_empty() {
            bind.push(Value::Text(fts_expr));
            sql.push_str(&format!(
                " AND EXISTS (
                    SELECT 1 FROM search_index s
                    WHERE s.message_id = a.message_id
                      AND s.source_kind = 'transcript'
                      AND search_index MATCH ?{}
                )",
                bind.len()
            ));
        }
    }

    bind.push(Value::Integer(limit));
    let l_idx = bind.len();
    bind.push(Value::Integer(offset));
    let o_idx = bind.len();
    sql.push_str(&format!(
        " ORDER BY COALESCE(a.date, m.date) DESC, a.id DESC LIMIT ?{l_idx} OFFSET ?{o_idx}"
    ));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(bind), |r| {
        Ok(VoiceMessageItemDto {
            attachment_id: r.get(0)?,
            message_id: r.get(1)?,
            peer_id: r.get(2)?,
            peer_title: r.get(3)?,
            from_id: r.get(4)?,
            sender_name: r.get(5)?,
            date: r.get(6)?,
            duration_sec: r.get(7)?,
            waveform_json: r.get(8)?,
            transcript: r.get(9)?,
            transcript_state: r.get(10)?,
            local_path: r.get(11)?,
            download_status: r.get(12)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn attach_attachments(conn: &Connection, msgs: &mut [MessageDto]) -> Result<(), AppError> {
    if msgs.is_empty() {
        return Ok(());
    }
    let placeholders = vec!["?"; msgs.len()].join(",");
    let sql = format!(
        "SELECT id, message_id, peer_id, att_type, vk_owner_id, vk_media_id, date, title, ext,
                mime_type, local_path, preview_local_path, sha256, size_bytes, width, height, duration_sec,
                waveform_json, transcript, transcript_state, metadata_json, download_status, error_message
         FROM attachments
         WHERE message_id IN ({placeholders})
         ORDER BY id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let bind: Vec<Value> = msgs.iter().map(|m| Value::Integer(m.id)).collect();
    let rows = stmt.query_map(rusqlite::params_from_iter(bind), |r| {
        Ok(AttachmentDto {
            id: r.get(0)?,
            message_id: r.get(1)?,
            peer_id: r.get(2)?,
            att_type: r.get(3)?,
            vk_owner_id: r.get(4)?,
            vk_media_id: r.get(5)?,
            date: r.get(6)?,
            title: r.get(7)?,
            ext: r.get(8)?,
            mime_type: r.get(9)?,
            local_path: r.get(10)?,
            preview_local_path: r.get(11)?,
            sha256: r.get(12)?,
            size_bytes: r.get(13)?,
            width: r.get(14)?,
            height: r.get(15)?,
            duration_sec: r.get(16)?,
            waveform_json: r.get(17)?,
            transcript: r.get(18)?,
            transcript_state: r.get(19)?,
            metadata_json: r.get(20)?,
            download_status: r.get(21)?,
            error_message: r.get(22)?,
        })
    })?;

    let mut by_msg: HashMap<i64, Vec<AttachmentDto>> = HashMap::new();
    for row in rows {
        let att = row?;
        by_msg.entry(att.message_id).or_default().push(att);
    }

    for msg in msgs.iter_mut() {
        if let Some(list) = by_msg.remove(&msg.id) {
            msg.attachments = list;
        }
    }
    Ok(())
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn fts5_searches_messages_and_voice_transcripts_without_duplicates_or_syntax_errors() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_peer(&PeerRecord {
            peer_id: 100,
            peer_type: "user".into(),
            title: "Test User".into(),
            photo_url: None,
            last_synced_at: Some(1_700_000_000),
            message_count: 0,
            updated_at: 1_700_000_000,
        })
        .unwrap();

        let batch = vec![
            MessageInput {
                peer_id: 100,
                vk_message_id: 1,
                cmid: Some(1),
                from_id: 100,
                date: 1_700_000_100,
                body: "Встречаемся завтра у вокзала".into(),
                reply_to_vk_id: None,
                fwd_json: None,
                is_outgoing: false,
                source: "api".into(),
                attachments: vec![AttachmentInput {
                    att_type: "link".into(),
                    vk_owner_id: None,
                    vk_media_id: None,
                    vk_access_key: None,
                    date: Some(1_700_000_100),
                    title: Some("Ссылка".into()),
                    ext: None,
                    mime_type: None,
                    url: None,
                    width: None,
                    height: None,
                    duration_sec: None,
                    waveform_json: None,
                    transcript: None,
                    transcript_state: None,
                    metadata_json: None,
                    download_status: "metadata_only".into(),
                }],
            },
            MessageInput {
                peer_id: 100,
                vk_message_id: 2,
                cmid: Some(2),
                from_id: 100,
                date: 1_700_000_200,
                body: "".into(),
                reply_to_vk_id: None,
                fwd_json: None,
                is_outgoing: true,
                source: "api".into(),
                attachments: vec![AttachmentInput {
                    att_type: "audio_message".into(),
                    vk_owner_id: Some(100),
                    vk_media_id: Some(55),
                    vk_access_key: None,
                    date: Some(1_700_000_200),
                    title: Some("voice_55.ogg".into()),
                    ext: Some("ogg".into()),
                    mime_type: Some("audio/ogg".into()),
                    url: Some("https://psv4.userapi.com/voice.ogg?sign=abc".into()),
                    width: None,
                    height: None,
                    duration_sec: Some(14),
                    waveform_json: Some("[1,5,12,8]".into()),
                    transcript: Some("Захвати Документы на подпись пожалуйста".into()),
                    transcript_state: Some("done".into()),
                    metadata_json: None,
                    download_status: "pending".into(),
                }],
            },
        ];

        db.upsert_messages_batch(&batch).unwrap();
        // Re-upsert must NOT duplicate NULL-id link attachments
        db.upsert_messages_batch(&batch).unwrap();
        let msgs = db.get_messages(100, 10, 0, None).unwrap();
        assert_eq!(msgs[1].attachments.len(), 1);

        // Punctuation-only query must safely return empty instead of SQL syntax error
        let punct = db
            .search_fts(&SearchQuery {
                query: "--- _".into(),
                peer_id: None,
                from_id: None,
                date_from: None,
                date_to: None,
                source_kind: None,
                att_type: None,
                limit: None,
                offset: None,
            })
            .unwrap();
        assert!(punct.is_empty());

        // Case-insensitive Cyrillic voice transcript filter
        let voice_hits = db
            .list_voice_messages(&VoiceFilter {
                peer_id: Some(100),
                transcript_filter: Some("with_transcript".into()),
                query: Some("документы".into()),
                limit: None,
                offset: None,
            })
            .unwrap();
        assert_eq!(voice_hits.len(), 1);
    }

    #[test]
    fn exports_voice_transcripts_and_dialog_streaming() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_peer(&PeerRecord {
            peer_id: 200,
            peer_type: "user".into(),
            title: "Alice".into(),
            photo_url: None,
            last_synced_at: None,
            message_count: 0,
            updated_at: 1_700_000_000,
        })
        .unwrap();
        db.upsert_messages_batch(&[MessageInput {
            peer_id: 200,
            vk_message_id: 10,
            cmid: None,
            from_id: 200,
            date: 1_700_000_500,
            body: "Привет текстовый".into(),
            reply_to_vk_id: None,
            fwd_json: None,
            is_outgoing: false,
            source: "api".into(),
            attachments: vec![AttachmentInput {
                att_type: "audio_message".into(),
                vk_owner_id: Some(200),
                vk_media_id: Some(1),
                vk_access_key: None,
                date: Some(1_700_000_500),
                title: None,
                ext: Some("ogg".into()),
                mime_type: None,
                url: None,
                width: None,
                height: None,
                duration_sec: Some(5),
                waveform_json: None,
                transcript: Some("Привет голосовой".into()),
                transcript_state: Some("done".into()),
                metadata_json: None,
                download_status: "downloaded".into(),
            }],
        }])
        .unwrap();

        let dir = tempdir().unwrap();
        let md_path = dir.path().join("transcripts.md");
        let res = db.export_voice_transcripts(Some(200), "md", &md_path).unwrap();
        assert_eq!(res.items_exported, 1);
        assert!(fs::read_to_string(md_path).unwrap().contains("Привет голосовой"));

        let html_path = dir.path().join("dialog.html");
        let res_d = db.export_dialog(200, "html", &html_path).unwrap();
        assert_eq!(res_d.items_exported, 1);
        assert!(fs::read_to_string(html_path).unwrap().contains("Привет текстовый"));
    }
}
