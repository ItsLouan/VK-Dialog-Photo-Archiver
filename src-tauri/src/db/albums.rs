use crate::db::Database;
use crate::error::AppError;
use rusqlite::params;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedAlbumDto {
    pub owner_id: i64,
    pub album_id: i64,
    pub owner_name: String,
    pub title: String,
    pub description: String,
    pub size: i64,
    pub downloaded_count: i64,
    pub cover_url: Option<String>,
    pub cover_local_path: Option<String>,
    pub last_synced_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPhotoDto {
    pub id: i64,
    pub owner_id: i64,
    pub album_id: i64,
    pub photo_id: i64,
    pub date: i64,
    pub text: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub url: Option<String>,
    pub local_path: Option<String>,
    pub sha256: Option<String>,
    pub size_bytes: Option<i64>,
    pub download_status: String,
}

#[derive(Debug, Clone)]
pub struct AlbumPhotoInput {
    pub owner_id: i64,
    pub album_id: i64,
    pub photo_id: i64,
    pub date: i64,
    pub text: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PendingAlbumPhoto {
    pub id: i64,
    pub owner_id: i64,
    pub album_id: i64,
    pub photo_id: i64,
    pub date: i64,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateItemDto {
    pub source_kind: String,
    pub item_id: i64,
    pub owner_or_peer_id: i64,
    pub container_title: String,
    pub local_path: String,
    pub size_bytes: i64,
    pub date: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroupDto {
    pub sha256: String,
    pub size_bytes: i64,
    pub count: usize,
    pub wasted_bytes: i64,
    pub items: Vec<DuplicateItemDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatesReportDto {
    pub total_groups: usize,
    pub total_duplicate_files: usize,
    pub total_wasted_bytes: i64,
    pub groups: Vec<DuplicateGroupDto>,
}

impl Database {
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_album(
        &self,
        owner_id: i64,
        album_id: i64,
        owner_name: &str,
        title: &str,
        description: &str,
        size: i64,
        cover_url: Option<&str>,
    ) -> Result<(), AppError> {
        let now = chrono::Utc::now().timestamp();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO albums (owner_id, album_id, owner_name, title, description, size, cover_url, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(owner_id, album_id) DO UPDATE SET
                    owner_name = excluded.owner_name,
                    title = excluded.title,
                    description = excluded.description,
                    size = excluded.size,
                    cover_url = COALESCE(excluded.cover_url, albums.cover_url),
                    updated_at = excluded.updated_at",
                params![owner_id, album_id, owner_name, title, description, size, cover_url, now],
            )?;
            Ok(())
        })
    }

    pub fn upsert_album_photos_batch(
        &self,
        items: &[AlbumPhotoInput],
        retry_failed: bool,
    ) -> Result<Vec<PendingAlbumPhoto>, AppError> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let mut pending_out = Vec::new();
            {
                let mut upsert_stmt = tx.prepare(
                    "INSERT INTO album_photos (owner_id, album_id, photo_id, date, text, width, height, url, download_status)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(owner_id, album_id, photo_id) DO UPDATE SET
                        date = excluded.date,
                        text = excluded.text,
                        width = COALESCE(excluded.width, album_photos.width),
                        height = COALESCE(excluded.height, album_photos.height),
                        url = COALESCE(excluded.url, album_photos.url),
                        download_status = CASE
                            WHEN album_photos.download_status = 'downloaded' AND album_photos.local_path IS NOT NULL
                                THEN 'downloaded'
                            WHEN album_photos.download_status = 'failed' AND ?10 = 0
                                THEN 'failed'
                            WHEN COALESCE(excluded.url, album_photos.url) IS NOT NULL
                                THEN 'pending'
                            ELSE album_photos.download_status
                        END",
                )?;
                let mut check_stmt = tx.prepare(
                    "SELECT id, download_status, url
                     FROM album_photos
                     WHERE owner_id = ?1 AND album_id = ?2 AND photo_id = ?3
                     LIMIT 1",
                )?;
                let retry_flag: i64 = if retry_failed { 1 } else { 0 };
                for item in items {
                    let status = if item.url.is_some() {
                        "pending"
                    } else {
                        "metadata_only"
                    };
                    upsert_stmt.execute(params![
                        item.owner_id,
                        item.album_id,
                        item.photo_id,
                        item.date,
                        item.text,
                        item.width,
                        item.height,
                        item.url,
                        status,
                        retry_flag,
                    ])?;

                    let row: (i64, String, Option<String>) = check_stmt.query_row(
                        params![item.owner_id, item.album_id, item.photo_id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )?;
                    if row.1 == "pending" && row.2.is_some() {
                        pending_out.push(PendingAlbumPhoto {
                            id: row.0,
                            owner_id: item.owner_id,
                            album_id: item.album_id,
                            photo_id: item.photo_id,
                            date: item.date,
                            url: row.2,
                        });
                    }
                }
            }
            tx.commit()?;
            Ok(pending_out)
        })
    }

    pub fn get_pending_album_photos(
        &self,
        owner_id: i64,
        album_id: i64,
        include_failed: bool,
    ) -> Result<Vec<PendingAlbumPhoto>, AppError> {
        self.with_conn(|conn| {
            let sql = if include_failed {
                "SELECT id, owner_id, album_id, photo_id, date, url
                 FROM album_photos
                 WHERE owner_id = ?1 AND album_id = ?2
                   AND download_status IN ('pending', 'failed')
                   AND url IS NOT NULL
                 ORDER BY date DESC, photo_id DESC"
            } else {
                "SELECT id, owner_id, album_id, photo_id, date, url
                 FROM album_photos
                 WHERE owner_id = ?1 AND album_id = ?2
                   AND download_status = 'pending'
                   AND url IS NOT NULL
                 ORDER BY date DESC, photo_id DESC"
            };
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map(params![owner_id, album_id], |r| {
                Ok(PendingAlbumPhoto {
                    id: r.get(0)?,
                    owner_id: r.get(1)?,
                    album_id: r.get(2)?,
                    photo_id: r.get(3)?,
                    date: r.get(4)?,
                    url: r.get(5)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn mark_album_photo_downloaded(
        &self,
        id: i64,
        local_path: &str,
        sha256: &str,
        size_bytes: i64,
    ) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE album_photos
                 SET local_path = ?2,
                     sha256 = ?3,
                     size_bytes = ?4,
                     download_status = 'downloaded',
                     error_message = NULL
                 WHERE id = ?1",
                params![id, local_path, sha256, size_bytes],
            )?;
            Ok(())
        })
    }

    pub fn mark_album_photo_failed(&self, id: i64, error_message: &str) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE album_photos
                 SET download_status = 'failed',
                     error_message = ?2
                 WHERE id = ?1",
                params![id, error_message],
            )?;
            Ok(())
        })
    }

    pub fn mark_album_cover(
        &self,
        owner_id: i64,
        album_id: i64,
        cover_local_path: &str,
    ) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE albums SET cover_local_path = ?3 WHERE owner_id = ?1 AND album_id = ?2",
                params![owner_id, album_id, cover_local_path],
            )?;
            Ok(())
        })
    }

    pub fn mark_album_synced(&self, owner_id: i64, album_id: i64) -> Result<(), AppError> {
        let now = chrono::Utc::now().timestamp();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE albums
                 SET last_synced_at = ?3,
                     updated_at = ?3
                 WHERE owner_id = ?1 AND album_id = ?2",
                params![owner_id, album_id, now],
            )?;
            Ok(())
        })
    }

    pub fn list_archived_albums(&self) -> Result<Vec<ArchivedAlbumDto>, AppError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT a.owner_id,
                        a.album_id,
                        a.owner_name,
                        a.title,
                        a.description,
                        a.size,
                        (SELECT COUNT(*) FROM album_photos p
                         WHERE p.owner_id = a.owner_id
                           AND p.album_id = a.album_id
                           AND p.download_status = 'downloaded'
                           AND p.local_path IS NOT NULL) AS downloaded_count,
                        a.cover_url,
                        a.cover_local_path,
                        a.last_synced_at
                 FROM albums a
                 ORDER BY COALESCE(a.last_synced_at, a.updated_at) DESC, a.album_id ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(ArchivedAlbumDto {
                    owner_id: r.get(0)?,
                    album_id: r.get(1)?,
                    owner_name: r.get(2)?,
                    title: r.get(3)?,
                    description: r.get(4)?,
                    size: r.get(5)?,
                    downloaded_count: r.get(6)?,
                    cover_url: r.get(7)?,
                    cover_local_path: r.get(8)?,
                    last_synced_at: r.get(9)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn get_album_photos(
        &self,
        owner_id: i64,
        album_id: i64,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AlbumPhotoDto>, AppError> {
        let safe_limit = limit.clamp(1, 500);
        let safe_offset = offset.max(0);
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, owner_id, album_id, photo_id, date, text, width, height, url,
                        local_path, sha256, size_bytes, download_status
                 FROM album_photos
                 WHERE owner_id = ?1 AND album_id = ?2
                 ORDER BY date DESC, photo_id DESC
                 LIMIT ?3 OFFSET ?4",
            )?;
            let rows = stmt.query_map(
                params![owner_id, album_id, safe_limit, safe_offset],
                |r| {
                    Ok(AlbumPhotoDto {
                        id: r.get(0)?,
                        owner_id: r.get(1)?,
                        album_id: r.get(2)?,
                        photo_id: r.get(3)?,
                        date: r.get(4)?,
                        text: r.get(5)?,
                        width: r.get(6)?,
                        height: r.get(7)?,
                        url: r.get(8)?,
                        local_path: r.get(9)?,
                        sha256: r.get(10)?,
                        size_bytes: r.get(11)?,
                        download_status: r.get(12)?,
                    })
                },
            )?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn find_sha256_duplicates(&self, limit: i64) -> Result<DuplicatesReportDto, AppError> {
        let max_groups = limit.clamp(1, 1000) as usize;
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "WITH combined AS (
                    SELECT att.sha256 AS sha256,
                           'dialog' AS source_kind,
                           att.id AS item_id,
                           att.peer_id AS owner_or_peer_id,
                           COALESCE(p.title, 'Диалог ' || att.peer_id) AS container_title,
                           att.local_path AS local_path,
                           COALESCE(att.size_bytes, 0) AS size_bytes,
                           att.date AS item_date
                    FROM attachments att
                    LEFT JOIN peers p ON p.peer_id = att.peer_id
                    WHERE att.sha256 IS NOT NULL AND att.sha256 != ''
                      AND att.local_path IS NOT NULL AND att.download_status = 'downloaded'
                    UNION ALL
                    SELECT ap.sha256 AS sha256,
                           'album' AS source_kind,
                           ap.id AS item_id,
                           ap.owner_id AS owner_or_peer_id,
                           COALESCE(al.title, 'Альбом ' || ap.album_id) AS container_title,
                           ap.local_path AS local_path,
                           COALESCE(ap.size_bytes, 0) AS size_bytes,
                           ap.date AS item_date
                    FROM album_photos ap
                    LEFT JOIN albums al ON al.owner_id = ap.owner_id AND al.album_id = ap.album_id
                    WHERE ap.sha256 IS NOT NULL AND ap.sha256 != ''
                      AND ap.local_path IS NOT NULL AND ap.download_status = 'downloaded'
                ),
                dup_hashes AS (
                    SELECT sha256
                    FROM combined
                    GROUP BY sha256
                    HAVING COUNT(DISTINCT local_path) >= 2
                )
                SELECT c.sha256,
                       c.source_kind,
                       c.item_id,
                       c.owner_or_peer_id,
                       c.container_title,
                       c.local_path,
                       c.size_bytes,
                       c.item_date
                FROM combined c
                INNER JOIN dup_hashes d ON d.sha256 = c.sha256
                ORDER BY c.size_bytes DESC, c.sha256 ASC, c.item_date DESC",
            )?;

            let mut by_hash: HashMap<String, Vec<DuplicateItemDto>> = HashMap::new();
            let mut seen_paths: HashMap<String, HashSet<String>> = HashMap::new();

            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    DuplicateItemDto {
                        source_kind: r.get(1)?,
                        item_id: r.get(2)?,
                        owner_or_peer_id: r.get(3)?,
                        container_title: r.get(4)?,
                        local_path: r.get(5)?,
                        size_bytes: r.get(6)?,
                        date: r.get(7)?,
                    },
                ))
            })?;

            for row in rows {
                let (sha, item) = row?;
                let paths = seen_paths.entry(sha.clone()).or_default();
                if paths.insert(item.local_path.clone()) {
                    by_hash.entry(sha).or_default().push(item);
                }
            }

            let mut groups: Vec<DuplicateGroupDto> = by_hash
                .into_iter()
                .filter_map(|(sha256, items)| {
                    if items.len() < 2 {
                        return None;
                    }
                    let size_bytes = items.iter().map(|i| i.size_bytes).max().unwrap_or(0);
                    let count = items.len();
                    let wasted_bytes = size_bytes.saturating_mul((count - 1) as i64);
                    Some(DuplicateGroupDto {
                        sha256,
                        size_bytes,
                        count,
                        wasted_bytes,
                        items,
                    })
                })
                .collect();

            groups.sort_by(|a, b| {
                b.wasted_bytes
                    .cmp(&a.wasted_bytes)
                    .then_with(|| b.count.cmp(&a.count))
                    .then_with(|| a.sha256.cmp(&b.sha256))
            });

            let total_groups = groups.len();
            let total_duplicate_files: usize = groups.iter().map(|g| g.count - 1).sum();
            let total_wasted_bytes: i64 = groups.iter().map(|g| g.wasted_bytes).sum();
            groups.truncate(max_groups);

            Ok(DuplicatesReportDto {
                total_groups,
                total_duplicate_files,
                total_wasted_bytes,
                groups,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::queries::{AttachmentInput, MessageInput, PeerRecord};

    #[test]
    fn stores_albums_photos_and_detects_cross_archive_sha256_duplicates() {
        let db = Database::open_in_memory().unwrap();

        db.upsert_album(
            100,
            -15,
            "Иван Петров",
            "Сохранённые фотографии",
            "",
            2,
            Some("https://sun9-1.userapi.com/c.jpg"),
        )
        .unwrap();

        let pending = db
            .upsert_album_photos_batch(
                &[
                    AlbumPhotoInput {
                        owner_id: 100,
                        album_id: -15,
                        photo_id: 1,
                        date: 1700000100,
                        text: "Первое фото".into(),
                        width: Some(1200),
                        height: Some(800),
                        url: Some("https://sun9-1.userapi.com/p1.jpg".into()),
                    },
                    AlbumPhotoInput {
                        owner_id: 100,
                        album_id: -15,
                        photo_id: 2,
                        date: 1700000200,
                        text: "Второе фото".into(),
                        width: Some(1000),
                        height: Some(1000),
                        url: Some("https://sun9-1.userapi.com/p2.jpg".into()),
                    },
                ],
                false,
            )
            .unwrap();
        assert_eq!(pending.len(), 2);

        let shared_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        db.mark_album_photo_downloaded(
            pending[1].id,
            "albums/owner_100/album_-15/photo_2.jpg",
            shared_hash,
            250_000,
        )
        .unwrap();
        db.mark_album_photo_failed(pending[0].id, "HTTP 500").unwrap();

        // Re-upserting with retry_failed = false must preserve both 'downloaded' and 'failed'
        let batch_no_retry = db
            .upsert_album_photos_batch(
                &[
                    AlbumPhotoInput {
                        owner_id: 100,
                        album_id: -15,
                        photo_id: 1,
                        date: 1700000100,
                        text: "Первое фото".into(),
                        width: Some(1200),
                        height: Some(800),
                        url: Some("https://sun9-1.userapi.com/p1.jpg".into()),
                    },
                    AlbumPhotoInput {
                        owner_id: 100,
                        album_id: -15,
                        photo_id: 2,
                        date: 1700000200,
                        text: "Обновлённая подпись".into(),
                        width: Some(1000),
                        height: Some(1000),
                        url: Some("https://sun9-1.userapi.com/p2_new.jpg".into()),
                    },
                ],
                false,
            )
            .unwrap();
        assert_eq!(batch_no_retry.len(), 0);

        // Re-upserting with retry_failed = true re-queues ONLY the failed photo (#1), keeping #2 downloaded
        let batch_retry = db
            .upsert_album_photos_batch(
                &[
                    AlbumPhotoInput {
                        owner_id: 100,
                        album_id: -15,
                        photo_id: 1,
                        date: 1700000100,
                        text: "Первое фото".into(),
                        width: Some(1200),
                        height: Some(800),
                        url: Some("https://sun9-1.userapi.com/p1.jpg".into()),
                    },
                    AlbumPhotoInput {
                        owner_id: 100,
                        album_id: -15,
                        photo_id: 2,
                        date: 1700000200,
                        text: "Обновлённая подпись".into(),
                        width: Some(1000),
                        height: Some(1000),
                        url: Some("https://sun9-1.userapi.com/p2_new.jpg".into()),
                    },
                ],
                true,
            )
            .unwrap();
        assert_eq!(batch_retry.len(), 1);
        assert_eq!(batch_retry[0].photo_id, 1);

        // Insert a dialog attachment with the exact same SHA-256 hash
        db.upsert_peer(&PeerRecord {
            peer_id: 42,
            peer_type: "user".into(),
            title: "Анна Смирнова".into(),
            photo_url: None,
            last_synced_at: None,
            message_count: 1,
            updated_at: 1700000300,
        })
        .unwrap();
        let chat_pending = db
            .upsert_messages_batch(&[MessageInput {
                peer_id: 42,
                vk_message_id: 500,
                cmid: Some(1),
                from_id: 42,
                date: 1700000300,
                body: "Вот то же самое фото".into(),
                reply_to_vk_id: None,
                fwd_json: None,
                is_outgoing: false,
                source: "api".into(),
                attachments: vec![AttachmentInput {
                    att_type: "photo".into(),
                    vk_owner_id: Some(42),
                    vk_media_id: Some(999),
                    vk_access_key: None,
                    date: Some(1700000300),
                    title: None,
                    ext: Some("jpg".into()),
                    mime_type: Some("image/jpeg".into()),
                    url: Some("https://sun9-1.userapi.com/chat.jpg".into()),
                    width: Some(1000),
                    height: Some(1000),
                    duration_sec: None,
                    waveform_json: None,
                    transcript: None,
                    transcript_state: None,
                    metadata_json: None,
                    download_status: "pending".into(),
                }],
            }])
            .unwrap();
        assert_eq!(chat_pending.len(), 1);
        db.mark_attachment_downloaded(
            chat_pending[0].attachment_id,
            "media/peer_42/photos/1_photo_42_999.jpg",
            shared_hash,
            250_000,
            Some("jpg"),
            Some("image/jpeg"),
        )
        .unwrap();

        let report = db.find_sha256_duplicates(100).unwrap();
        assert_eq!(report.total_groups, 1);
        assert_eq!(report.total_duplicate_files, 1);
        assert_eq!(report.total_wasted_bytes, 250_000);
        assert_eq!(report.groups[0].items.len(), 2);
    }
}
