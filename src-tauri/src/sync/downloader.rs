use crate::db::albums::PendingAlbumPhoto;
use crate::db::queries::PendingDownloadItem;
use crate::error::{redact_sensitive, AppError};
use reqwest::redirect::Policy;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::fs::{self, File, FileTimes};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tokio_util::sync::CancellationToken;
use url::{Host, Url};

const ALLOWED_CDN_SUFFIXES: &[&str] = &[
    "userapi.com",
    "vkuserphoto.ru",
    "vkuservideo.net",
    "vkuservideo.com",
    "vkvideo.ru",
    "okcdn.ru",
    "vkuseraudio.net",
    "vk-cdn.net",
    "vk.me",
    "vk.com",
    "mycdn.me",
];

#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub ext: String,
    pub mime_type: Option<String>,
}

pub fn validate_download_url(raw: &str) -> Result<Url, AppError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|_| AppError::UnsafeUrl("Некорректный URL вложения".into()))?;
    if parsed.scheme() != "https" {
        return Err(AppError::UnsafeUrl("Разрешён только протокол HTTPS".into()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::UnsafeUrl("Запрещены учётные данные в URL".into()));
    }
    if parsed.port().is_some() {
        return Err(AppError::UnsafeUrl("Запрещены нестандартные порты в URL".into()));
    }
    let Some(Host::Domain(domain)) = parsed.host() else {
        return Err(AppError::UnsafeUrl("Запрещены прямые IP-адреса".into()));
    };
    let host_lower = domain.to_ascii_lowercase();
    let allowed = ALLOWED_CDN_SUFFIXES.iter().any(|suffix| {
        host_lower == *suffix || host_lower.ends_with(&format!(".{suffix}"))
    });
    if !allowed {
        return Err(AppError::UnsafeUrl(format!(
            "Домен не входит в список доверенных CDN VK: {host_lower}"
        )));
    }
    Ok(parsed)
}

pub fn build_download_client() -> Result<Client, AppError> {
    let redirect_policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many redirects");
        }
        match validate_download_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(_) => attempt.error("Blocked redirect outside VK CDN allowlist"),
        }
    });

    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(90))
        .redirect(redirect_policy)
        .user_agent("VKArchive/3.0")
        .build()
        .map_err(|e| AppError::Network(e.to_string()))
}

pub fn sanitize_filename_component(raw: &str, max_chars: usize) -> String {
    let mut cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();

    cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() {
        cleaned = "file".to_string();
    }

    let upper = cleaned.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        cleaned = format!("_{cleaned}");
    }

    cleaned.chars().take(max_chars).collect()
}

fn infer_extension(
    item: &PendingDownloadItem,
    content_type: Option<&str>,
    url: &Url,
) -> String {
    if let Some(ct) = content_type {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        match mime.as_str() {
            "image/jpeg" | "image/jpg" => return "jpg".into(),
            "image/png" => return "png".into(),
            "image/webp" => return "webp".into(),
            "image/gif" => return "gif".into(),
            "audio/ogg" | "application/ogg" => return "ogg".into(),
            "audio/mpeg" | "audio/mp3" => return "mp3".into(),
            "video/mp4" => return "mp4".into(),
            "application/pdf" => return "pdf".into(),
            _ => {}
        }
    }

    if let Some(ext) = item.ext.as_deref() {
        let clean = sanitize_filename_component(ext, 10).to_ascii_lowercase();
        if !clean.is_empty() && clean != "file" {
            return clean;
        }
    }

    if let Some(seg) = url.path_segments().and_then(|mut s| s.next_back()) {
        if let Some((_, ext)) = seg.rsplit_once('.') {
            let clean = sanitize_filename_component(ext, 10).to_ascii_lowercase();
            if !clean.is_empty() && clean.len() <= 8 {
                return clean;
            }
        }
    }

    match item.att_type.as_str() {
        "photo" => "jpg".into(),
        "audio_message" => "ogg".into(),
        "video" => "mp4".into(),
        "audio" => "mp3".into(),
        "graffiti" | "sticker" => "png".into(),
        _ => "bin".into(),
    }
}

fn build_relative_target(item: &PendingDownloadItem, ext: &str) -> PathBuf {
    let category = match item.att_type.as_str() {
        "photo" => "photos",
        "audio_message" => "voice",
        "doc" => "docs",
        "video" => "video",
        "audio" => "audio",
        "graffiti" | "sticker" => "stickers",
        _ => "other",
    };

    let base_stem = if item.att_type == "doc" || item.att_type == "audio" {
        let title_part = item
            .title
            .as_deref()
            .map(|t| {
                let stem = t.rsplit_once('.').map(|(s, _)| s).unwrap_or(t);
                sanitize_filename_component(stem, 48)
            })
            .unwrap_or_else(|| item.att_type.clone());
        format!(
            "{}_{}_{}",
            item.attachment_id,
            item.vk_media_id.unwrap_or(0),
            title_part
        )
    } else {
        format!(
            "{}_{}_{}_{}_{}",
            item.attachment_id,
            item.att_type,
            item.vk_owner_id.unwrap_or(0),
            item.vk_media_id.unwrap_or(0),
            item.date.unwrap_or(0)
        )
    };

    let filename = format!("{}.{ext}", sanitize_filename_component(&base_stem, 96));
    PathBuf::from("media")
        .join(format!("peer_{}", item.peer_id))
        .join(category)
        .join(filename)
}

pub fn video_base_stem(item: &PendingDownloadItem) -> String {
    sanitize_filename_component(
        &format!(
            "{}_video_{}_{}_{}",
            item.attachment_id,
            item.vk_owner_id.unwrap_or(0),
            item.vk_media_id.unwrap_or(0),
            item.date.unwrap_or(0)
        ),
        96,
    )
}

pub async fn download_preview_image(
    client: &Client,
    archive_root: &Path,
    peer_id: i64,
    attachment_id: i64,
    preview_url: &str,
    cancel: &CancellationToken,
) -> Result<String, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    let valid_url = validate_download_url(preview_url)?;
    fs::create_dir_all(archive_root)?;
    let canon_root = fs::canonicalize(archive_root)?;
    let rel_path = PathBuf::from("media")
        .join(format!("peer_{peer_id}"))
        .join("video")
        .join(format!("preview_{attachment_id}.jpg"));
    let dest_path = canon_root.join(&rel_path);
    if dest_path.exists() && fs::metadata(&dest_path)?.len() > 0 {
        return Ok(rel_path.to_string_lossy().replace('\\', "/"));
    }
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
        let canon_parent = fs::canonicalize(parent)?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(AppError::UnsafePath(
                "Путь назначения превью выходит за пределы архива".into(),
            ));
        }
    }
    let mut resp = client.get(valid_url).send().await?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!("HTTP {} для превью", resp.status())));
    }
    const MAX_PREVIEW_BYTES: usize = 10 * 1024 * 1024;
    if let Some(cl) = resp.content_length() {
        if cl == 0 || cl > MAX_PREVIEW_BYTES as u64 {
            return Err(AppError::Other("Недопустимый размер превью".into()));
        }
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        if bytes.len().saturating_add(chunk.len()) > MAX_PREVIEW_BYTES {
            return Err(AppError::Other("Недопустимый размер превью".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(AppError::Other("Недопустимый размер превью".into()));
    }
    let part_path = PathBuf::from(format!("{}.preview.{attachment_id}.part", dest_path.display()));
    if let Err(err) = fs::write(&part_path, &bytes).and_then(|_| fs::rename(&part_path, &dest_path)) {
        let _ = fs::remove_file(&part_path);
        return Err(err.into());
    }
    Ok(rel_path.to_string_lossy().replace('\\', "/"))
}

pub async fn download_album_cover_image(
    client: &Client,
    archive_root: &Path,
    owner_id: i64,
    album_id: i64,
    cover_url: &str,
    cancel: &CancellationToken,
) -> Result<String, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    let valid_url = validate_download_url(cover_url)?;
    fs::create_dir_all(archive_root)?;
    let canon_root = fs::canonicalize(archive_root)?;
    let rel_path = PathBuf::from("albums")
        .join(format!("owner_{owner_id}"))
        .join(format!("album_{album_id}"))
        .join("cover.jpg");
    let dest_path = canon_root.join(&rel_path);
    if dest_path.exists() && fs::metadata(&dest_path)?.len() > 0 {
        return Ok(rel_path.to_string_lossy().replace('\\', "/"));
    }
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
        let canon_parent = fs::canonicalize(parent)?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(AppError::UnsafePath(
                "Путь назначения обложки выходит за пределы архива".into(),
            ));
        }
    }
    let mut resp = client.get(valid_url).send().await?;
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "HTTP {} для обложки альбома",
            resp.status()
        )));
    }
    if let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        if !mime.starts_with("image/") && mime != "application/octet-stream" {
            return Err(AppError::UnsafeUrl(format!(
                "Неожиданный Content-Type для обложки: {mime}"
            )));
        }
    }
    const MAX_COVER_BYTES: usize = 10 * 1024 * 1024;
    if let Some(cl) = resp.content_length() {
        if cl == 0 || cl > MAX_COVER_BYTES as u64 {
            return Err(AppError::Other("Недопустимый размер обложки".into()));
        }
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        if bytes.len().saturating_add(chunk.len()) > MAX_COVER_BYTES {
            return Err(AppError::Other("Слишком большой файл обложки".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(AppError::Other("Пустой файл обложки".into()));
    }
    let part_path = PathBuf::from(format!("{}.cover.{album_id}.part", dest_path.display()));
    if let Err(err) = fs::write(&part_path, &bytes).and_then(|_| fs::rename(&part_path, &dest_path)) {
        let _ = fs::remove_file(&part_path);
        return Err(err.into());
    }
    Ok(rel_path.to_string_lossy().replace('\\', "/"))
}

pub async fn download_album_photo_atomic(
    client: &Client,
    archive_root: &Path,
    item: &PendingAlbumPhoto,
    max_file_size_bytes: u64,
    cancel: &CancellationToken,
) -> Result<DownloadOutcome, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    let raw_url = item
        .url
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Other("Отсутствует URL фотографии".into()))?;
    let valid_url = validate_download_url(raw_url)?;

    fs::create_dir_all(archive_root)?;
    let canon_root = fs::canonicalize(archive_root)?;

    let album_rel_dir = PathBuf::from("albums")
        .join(format!("owner_{}", item.owner_id))
        .join(format!("album_{}", item.album_id));

    for known_ext in ["jpg", "png", "webp", "gif", "heic"] {
        let candidate_rel = album_rel_dir.join(format!("photo_{}.{known_ext}", item.photo_id));
        let candidate_dest = canon_root.join(&candidate_rel);
        if candidate_dest.exists() {
            let meta = fs::metadata(&candidate_dest)?;
            if meta.len() > 0 {
                let sha = compute_file_sha256(&candidate_dest)?;
                return Ok(DownloadOutcome {
                    relative_path: candidate_rel.to_string_lossy().replace('\\', "/"),
                    sha256: sha,
                    size_bytes: meta.len() as i64,
                    ext: known_ext.to_string(),
                    mime_type: None,
                });
            }
        }
    }

    let mut attempt = 0u32;
    let mut resp = loop {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        attempt += 1;
        let res = client.get(valid_url.clone()).send().await;
        match res {
            Ok(r) if r.status().is_success() => break r,
            Ok(r) if (r.status().as_u16() == 429 || r.status().is_server_error()) && attempt < 3 => {
                tokio::time::sleep(Duration::from_millis(600 * u64::from(attempt))).await;
            }
            Ok(r) => {
                return Err(AppError::Network(format!(
                    "HTTP {} при скачивании фото #{}",
                    r.status(),
                    item.photo_id
                )));
            }
            Err(_) if attempt < 3 => {
                tokio::time::sleep(Duration::from_millis(600 * u64::from(attempt))).await;
            }
            Err(e) => {
                return Err(AppError::Network(redact_sensitive(&e.to_string())));
            }
        }
    };

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let mut ext = "jpg".to_string();
    if let Some(ct) = content_type.as_deref() {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        if !mime.starts_with("image/") && mime != "application/octet-stream" {
            return Err(AppError::UnsafeUrl(format!(
                "Неожиданный Content-Type для фото альбома: {mime}"
            )));
        }
        ext = match mime.as_str() {
            "image/png" => "png".into(),
            "image/webp" => "webp".into(),
            "image/gif" => "gif".into(),
            "image/heic" | "image/heif" => "heic".into(),
            _ => "jpg".into(),
        };
    }

    let expected_len = resp.content_length();
    if let Some(len) = expected_len {
        if len > max_file_size_bytes {
            return Err(AppError::Other(format!(
                "Фото превышает лимит размера ({len} > {max_file_size_bytes} байт)"
            )));
        }
    }

    let rel_path = album_rel_dir.join(format!("photo_{}.{ext}", item.photo_id));
    let dest_path = canon_root.join(&rel_path);
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
        let canon_parent = fs::canonicalize(parent)?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(AppError::UnsafePath(
                "Путь назначения выходит за пределы каталога архива".into(),
            ));
        }
    }

    let part_path = PathBuf::from(format!("{}.{}.part", dest_path.display(), item.id));
    let mut file = File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;

    let stream_res: Result<(), AppError> = loop {
        if cancel.is_cancelled() {
            break Err(AppError::Cancelled);
        }
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if cancel.is_cancelled() {
                    break Err(AppError::Cancelled);
                }
                written = written.saturating_add(chunk.len() as u64);
                if written > max_file_size_bytes {
                    break Err(AppError::Other("Превышен максимальный размер файла".into()));
                }
                file.write_all(&chunk)?;
                hasher.update(&chunk);
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(AppError::Network(redact_sensitive(&e.to_string()))),
        }
    };

    if let Err(err) = stream_res {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }
    if written == 0 {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(AppError::Network("Сервер вернул пустой файл (0 байт)".into()));
    }
    if let Some(exp) = expected_len {
        if written != exp {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(AppError::Network(format!(
                "Неполная загрузка файла ({written} из {exp} байт)"
            )));
        }
    }

    if let Err(err) = file.flush() {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(err.into());
    }
    if item.date > 0 {
        let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(item.date as u64);
        let _ = file.set_times(FileTimes::new().set_modified(mtime));
    }
    drop(file);

    if let Err(err) = fs::rename(&part_path, &dest_path) {
        let _ = fs::remove_file(&part_path);
        return Err(err.into());
    }
    let sha = hex::encode(hasher.finalize());

    Ok(DownloadOutcome {
        relative_path: rel_path.to_string_lossy().replace('\\', "/"),
        sha256: sha,
        size_bytes: written as i64,
        ext,
        mime_type: content_type,
    })
}

pub async fn download_attachment_atomic(
    client: &Client,
    archive_root: &Path,
    item: &PendingDownloadItem,
    max_file_size_bytes: u64,
    cancel: &CancellationToken,
) -> Result<DownloadOutcome, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }

    let raw_url = item
        .url
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Other("Отсутствует URL вложения".into()))?;
    let valid_url = validate_download_url(raw_url)?;

    if item.att_type == "video"
        && (item.ext.as_deref() == Some("m3u8") || valid_url.path().ends_with(".m3u8"))
    {
        let stem = video_base_stem(item);
        let hls_res = crate::sync::hls::download_hls_video_atomic(
            client,
            archive_root,
            item.peer_id,
            item.attachment_id,
            &stem,
            valid_url.as_str(),
            item.date,
            max_file_size_bytes,
            cancel,
        )
        .await?;
        return Ok(DownloadOutcome {
            relative_path: hls_res.relative_path,
            sha256: hls_res.sha256,
            size_bytes: hls_res.size_bytes,
            ext: hls_res.ext,
            mime_type: Some(hls_res.mime_type),
        });
    }

    fs::create_dir_all(archive_root)?;
    let canon_root = fs::canonicalize(archive_root)?;

    // Pre-check disk before issuing HTTP request when expected extension is known
    if let Some(known_ext) = item.ext.as_deref().filter(|e| !e.is_empty()) {
        let pre_rel = build_relative_target(item, &sanitize_filename_component(known_ext, 10).to_ascii_lowercase());
        let pre_dest = canon_root.join(&pre_rel);
        if pre_dest.exists() {
            let meta = fs::metadata(&pre_dest)?;
            if meta.len() > 0 {
                let sha = compute_file_sha256(&pre_dest)?;
                return Ok(DownloadOutcome {
                    relative_path: pre_rel.to_string_lossy().replace('\\', "/"),
                    sha256: sha,
                    size_bytes: meta.len() as i64,
                    ext: known_ext.to_ascii_lowercase(),
                    mime_type: None,
                });
            }
        }
    }

    let mut attempt = 0u32;
    let mut resp = loop {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        attempt += 1;
        let res = client.get(valid_url.clone()).send().await;
        match res {
            Ok(r) if r.status().is_success() => break r,
            Ok(r) if (r.status().as_u16() == 429 || r.status().is_server_error()) && attempt < 3 => {
                tokio::time::sleep(Duration::from_millis(600 * u64::from(attempt))).await;
            }
            Ok(r) => {
                return Err(AppError::Network(format!(
                    "HTTP {} при скачивании вложения #{}",
                    r.status(),
                    item.attachment_id
                )));
            }
            Err(e) if attempt < 3 => {
                let _ = e;
                tokio::time::sleep(Duration::from_millis(600 * u64::from(attempt))).await;
            }
            Err(e) => {
                return Err(AppError::Network(redact_sensitive(&e.to_string())));
            }
        }
    };

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    if let Some(ct) = content_type.as_deref() {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        if item.att_type != "doc" && (mime == "text/html" || mime == "application/xhtml+xml") {
            return Err(AppError::UnsafeUrl(format!(
                "Сервер вернул HTML вместо медиафайла ({mime})"
            )));
        }
        if item.att_type == "photo" && !mime.starts_with("image/") && mime != "application/octet-stream" {
            return Err(AppError::UnsafeUrl(format!(
                "Неожиданный Content-Type для фото: {mime}"
            )));
        }
    }

    let expected_len = resp.content_length();
    if let Some(len) = expected_len {
        if len > max_file_size_bytes {
            return Err(AppError::Other(format!(
                "Файл превышает лимит размера ({len} > {max_file_size_bytes} байт)"
            )));
        }
    }

    let ext = infer_extension(item, content_type.as_deref(), &valid_url);
    let rel_path = build_relative_target(item, &ext);
    let dest_path = canon_root.join(&rel_path);

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
        let canon_parent = fs::canonicalize(parent)?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(AppError::UnsafePath(
                "Путь назначения выходит за пределы каталога архива".into(),
            ));
        }
    }

    if dest_path.exists() {
        let meta = fs::metadata(&dest_path)?;
        if meta.len() > 0 {
            let sha = compute_file_sha256(&dest_path)?;
            return Ok(DownloadOutcome {
                relative_path: rel_path.to_string_lossy().replace('\\', "/"),
                sha256: sha,
                size_bytes: meta.len() as i64,
                ext,
                mime_type: content_type,
            });
        }
    }

    let part_path = PathBuf::from(format!("{}.{}.part", dest_path.display(), item.attachment_id));
    let mut file = File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;

    let stream_res: Result<(), AppError> = loop {
        if cancel.is_cancelled() {
            break Err(AppError::Cancelled);
        }
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if cancel.is_cancelled() {
                    break Err(AppError::Cancelled);
                }
                written = written.saturating_add(chunk.len() as u64);
                if written > max_file_size_bytes {
                    break Err(AppError::Other("Превышен максимальный размер файла".into()));
                }
                file.write_all(&chunk)?;
                hasher.update(&chunk);
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(AppError::Network(redact_sensitive(&e.to_string()))),
        }
    };

    if let Err(err) = stream_res {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    if written == 0 {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(AppError::Network("Сервер вернул пустой файл (0 байт)".into()));
    }

    if let Some(exp) = expected_len {
        if written != exp {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(AppError::Network(format!(
                "Неполная загрузка файла ({written} из {exp} байт)"
            )));
        }
    }

    if let Err(err) = file.flush() {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(err.into());
    }
    if let Some(ts) = item.date.filter(|&d| d > 0) {
        let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(ts as u64);
        let _ = file.set_times(FileTimes::new().set_modified(mtime));
    }
    drop(file);

    if let Err(err) = fs::rename(&part_path, &dest_path) {
        let _ = fs::remove_file(&part_path);
        return Err(err.into());
    }
    let sha = hex::encode(hasher.finalize());

    Ok(DownloadOutcome {
        relative_path: rel_path.to_string_lossy().replace('\\', "/"),
        sha256: sha,
        size_bytes: written as i64,
        ext,
        mime_type: content_type,
    })
}

fn compute_file_sha256(path: &Path) -> Result<String, AppError> {
    use std::io::Read;
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_vk_cdn_urls_and_blocks_ssrf() {
        assert!(validate_download_url("https://sun9-42.userapi.com/impf/abc.jpg?sign=1").is_ok());
        assert!(validate_download_url("https://psv4.vkuseraudio.net/voice.ogg").is_ok());
        assert!(validate_download_url("http://sun9-42.userapi.com/abc.jpg").is_err());
        assert!(validate_download_url("https://127.0.0.1/secret").is_err());
        assert!(validate_download_url("https://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_download_url("https://evil-userapi.com/file.jpg").is_err());
        assert!(validate_download_url("https://user:pass@sun9-42.userapi.com/a.jpg").is_err());
        assert!(validate_download_url("https://sun9-42.userapi.com:8443/a.jpg").is_err());
    }

    #[test]
    fn sanitizes_windows_reserved_names_and_control_chars() {
        assert_eq!(sanitize_filename_component("CON", 50), "_CON");
        assert_eq!(sanitize_filename_component("a<b>c:d/e\x07...", 50), "a_b_c_d_e_");
    }
}
