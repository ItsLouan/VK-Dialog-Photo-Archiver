use crate::error::{redact_sensitive, AppError};
use crate::sync::downloader::validate_download_url;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::fs::{self, File, FileTimes};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Debug, Clone)]
pub struct HlsDownloadResult {
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub ext: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMediaPlaylist {
    pub init_map_url: Option<String>,
    pub segment_urls: Vec<String>,
}

pub fn select_best_variant_url(master_m3u8: &str, base_url: &Url) -> Result<Option<String>, AppError> {
    let lines: Vec<&str> = master_m3u8.lines().map(str::trim).collect();
    let mut best_bw: i64 = -1;
    let mut best_url: Option<String> = None;

    for (idx, line) in lines.iter().enumerate() {
        if line.starts_with("#EXT-X-STREAM-INF:") {
            let bw = parse_bandwidth(line).unwrap_or(0);
            if let Some(uri_line) = lines.iter().skip(idx + 1).find(|l| !l.is_empty() && !l.starts_with('#')) {
                let resolved = base_url
                    .join(uri_line)
                    .map_err(|_| AppError::UnsafeUrl("Некорректный URI варианта HLS".into()))?;
                validate_download_url(resolved.as_str())?;
                if bw >= best_bw {
                    best_bw = bw;
                    best_url = Some(resolved.to_string());
                }
            }
        }
    }
    Ok(best_url)
}

const MAX_PLAYLIST_BYTES: usize = 4 * 1024 * 1024;
const MAX_HLS_SEGMENTS: usize = 10_000;

pub fn parse_media_playlist(playlist_m3u8: &str, base_url: &Url) -> Result<ParsedMediaPlaylist, AppError> {
    let mut init_map_url: Option<String> = None;
    let mut segment_urls = Vec::new();

    for raw in playlist_m3u8.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("#EXT-X-KEY:") || line.starts_with("#EXT-X-SESSION-KEY:") {
            if !line.contains("METHOD=NONE") {
                return Err(AppError::Other(
                    "HLS-поток зашифрован (DRM/AES-128), скачивание не поддерживается".into(),
                ));
            }
            continue;
        }
        if line.starts_with("#EXT-X-MAP:") {
            if let Some(uri) = extract_quoted_attr(line, "URI") {
                let resolved = base_url
                    .join(&uri)
                    .map_err(|_| AppError::UnsafeUrl("Некорректный URI #EXT-X-MAP".into()))?;
                validate_download_url(resolved.as_str())?;
                init_map_url = Some(resolved.to_string());
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if segment_urls.len() >= MAX_HLS_SEGMENTS {
            return Err(AppError::Other(
                "HLS-плейлист превышает допустимое число сегментов".into(),
            ));
        }
        let resolved = base_url
            .join(line)
            .map_err(|_| AppError::UnsafeUrl("Некорректный URI сегмента HLS".into()))?;
        validate_download_url(resolved.as_str())?;
        segment_urls.push(resolved.to_string());
    }

    Ok(ParsedMediaPlaylist {
        init_map_url,
        segment_urls,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn download_hls_video_atomic(
    client: &Client,
    archive_root: &Path,
    peer_id: i64,
    attachment_id: i64,
    base_stem: &str,
    playlist_url: &str,
    mtime_unix: Option<i64>,
    max_file_size_bytes: u64,
    cancel: &CancellationToken,
) -> Result<HlsDownloadResult, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }

    let root_url = validate_download_url(playlist_url)?;
    let first_text = fetch_text(client, &root_url, cancel).await?;

    let (media_url, media_text) = if let Some(variant) = select_best_variant_url(&first_text, &root_url)? {
        let v_url = validate_download_url(&variant)?;
        let v_text = fetch_text(client, &v_url, cancel).await?;
        (v_url, v_text)
    } else {
        (root_url, first_text)
    };

    let parsed = parse_media_playlist(&media_text, &media_url)?;
    if parsed.segment_urls.is_empty() {
        return Err(AppError::Network("HLS-плейлист не содержит сегментов".into()));
    }

    let is_fmp4 = parsed.init_map_url.is_some();
    let ext = if is_fmp4 { "mp4" } else { "ts" };
    let mime_type = if is_fmp4 { "video/mp4" } else { "video/mp2t" };

    fs::create_dir_all(archive_root)?;
    let canon_root = fs::canonicalize(archive_root)?;
    let rel_path = PathBuf::from("media")
        .join(format!("peer_{peer_id}"))
        .join("video")
        .join(format!("{base_stem}.{ext}"));
    let dest_path = canon_root.join(&rel_path);

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
        let canon_parent = fs::canonicalize(parent)?;
        if !canon_parent.starts_with(&canon_root) {
            return Err(AppError::UnsafePath("Путь видео выходит за пределы архива".into()));
        }
    }

    if dest_path.exists() {
        let existing_len = fs::metadata(&dest_path)?.len();
        if existing_len > 0 {
            let mut existing_file = File::open(&dest_path)?;
            let mut existing_hasher = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = std::io::Read::read(&mut existing_file, &mut buf)?;
                if n == 0 {
                    break;
                }
                existing_hasher.update(&buf[..n]);
            }
            return Ok(HlsDownloadResult {
                relative_path: rel_path.to_string_lossy().replace('\\', "/"),
                sha256: hex::encode(existing_hasher.finalize()),
                size_bytes: existing_len as i64,
                ext: ext.to_string(),
                mime_type: mime_type.to_string(),
            });
        }
    }

    let part_path = PathBuf::from(format!("{}.{attachment_id}.part", dest_path.display()));
    let mut file = File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;

    let mut all_urls = Vec::with_capacity(parsed.segment_urls.len() + 1);
    if let Some(init) = parsed.init_map_url {
        all_urls.push(init);
    }
    all_urls.extend(parsed.segment_urls);

    let stream_res: Result<(), AppError> = async {
        for seg_str in all_urls {
            if cancel.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            let seg_url = validate_download_url(&seg_str)?;
            let seg_bytes = fetch_segment_with_retry(
                client,
                &seg_url,
                max_file_size_bytes.saturating_sub(written),
                cancel,
            )
            .await?;
            written = written.saturating_add(seg_bytes.len() as u64);
            if written > max_file_size_bytes {
                return Err(AppError::Other("HLS-видео превышает лимит размера".into()));
            }
            file.write_all(&seg_bytes)?;
            hasher.update(&seg_bytes);
        }
        Ok(())
    }
    .await;

    if let Err(err) = stream_res {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    if written == 0 {
        drop(file);
        let _ = fs::remove_file(&part_path);
        return Err(AppError::Network("HLS-видео пустое (0 байт)".into()));
    }

    file.flush()?;
    if let Some(ts) = mtime_unix.filter(|&d| d > 0) {
        let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(ts as u64);
        let _ = file.set_times(FileTimes::new().set_modified(mtime));
    }
    drop(file);

    fs::rename(&part_path, &dest_path)?;
    let sha256 = hex::encode(hasher.finalize());

    Ok(HlsDownloadResult {
        relative_path: rel_path.to_string_lossy().replace('\\', "/"),
        sha256,
        size_bytes: written as i64,
        ext: ext.to_string(),
        mime_type: mime_type.to_string(),
    })
}

async fn fetch_segment_with_retry(
    client: &Client,
    url: &Url,
    remaining_budget: u64,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, AppError> {
    for attempt in 0..3 {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        match client.get(url.clone()).send().await {
            Ok(mut resp) => {
                let status = resp.status();
                if status.is_success() {
                    if let Some(cl) = resp.content_length() {
                        if cl > remaining_budget {
                            return Err(AppError::Other("HLS-видео превышает лимит размера".into()));
                        }
                    }
                    let mut buf = Vec::new();
                    let mut failed = false;
                    loop {
                        match resp.chunk().await {
                            Ok(Some(chunk)) => {
                                if cancel.is_cancelled() {
                                    return Err(AppError::Cancelled);
                                }
                                if (buf.len() as u64).saturating_add(chunk.len() as u64) > remaining_budget {
                                    return Err(AppError::Other("HLS-видео превышает лимит размера".into()));
                                }
                                buf.extend_from_slice(&chunk);
                            }
                            Ok(None) => break,
                            Err(e) => {
                                if attempt == 2 {
                                    return Err(AppError::Network(redact_sensitive(&e.to_string())));
                                }
                                failed = true;
                                break;
                            }
                        }
                    }
                    if !failed {
                        return Ok(buf);
                    }
                } else if (status.as_u16() == 429 || status.is_server_error()) && attempt < 2 {
                    // retry below
                } else {
                    return Err(AppError::Network(format!("HTTP {} на сегменте HLS", status)));
                }
            }
            Err(e) => {
                if attempt == 2 {
                    return Err(AppError::Network(redact_sensitive(&e.to_string())));
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(400 * (1u64 << attempt))).await;
    }
    Err(AppError::Network("Не удалось скачать сегмент HLS".into()))
}

async fn fetch_text(client: &Client, url: &Url, cancel: &CancellationToken) -> Result<String, AppError> {
    for attempt in 0..3 {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        match client.get(url.clone()).send().await {
            Ok(mut resp) => {
                let status = resp.status();
                if status.is_success() {
                    if let Some(cl) = resp.content_length() {
                        if cl > MAX_PLAYLIST_BYTES as u64 {
                            return Err(AppError::Other("HLS-плейлист слишком большой".into()));
                        }
                    }
                    let mut buf = Vec::new();
                    let mut failed = false;
                    loop {
                        match resp.chunk().await {
                            Ok(Some(chunk)) => {
                                if cancel.is_cancelled() {
                                    return Err(AppError::Cancelled);
                                }
                                if buf.len().saturating_add(chunk.len()) > MAX_PLAYLIST_BYTES {
                                    return Err(AppError::Other("HLS-плейлист слишком большой".into()));
                                }
                                buf.extend_from_slice(&chunk);
                            }
                            Ok(None) => break,
                            Err(e) => {
                                if attempt == 2 {
                                    return Err(AppError::Network(redact_sensitive(&e.to_string())));
                                }
                                failed = true;
                                break;
                            }
                        }
                    }
                    if !failed {
                        return String::from_utf8(buf)
                            .map_err(|e| AppError::Other(format!("Некорректная кодировка HLS: {e}")));
                    }
                } else if (status.as_u16() == 429 || status.is_server_error()) && attempt < 2 {
                    // retry below
                } else {
                    return Err(AppError::Network(format!("HTTP {} при чтении HLS", status)));
                }
            }
            Err(e) => {
                if attempt == 2 {
                    return Err(AppError::Network(redact_sensitive(&e.to_string())));
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(400 * (1u64 << attempt))).await;
    }
    Err(AppError::Network("Не удалось загрузить HLS-плейлист".into()))
}

fn parse_bandwidth(line: &str) -> Option<i64> {
    let idx = line.find("BANDWIDTH=")?;
    let rest = &line[idx + "BANDWIDTH=".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn extract_quoted_attr(line: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = line.find(&needle)? + needle.len();
    let end = line[start..].find('"')?;
    Some(line[start..start + end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_highest_bandwidth_variant_and_resolves_relative_urls() {
        let master = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=500000\n\
            low/index.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=2500000\n\
            high/index.m3u8\n";
        let base = Url::parse("https://vd1.vkuservideo.net/v1/master.m3u8").unwrap();
        let picked = select_best_variant_url(master, &base).unwrap();
        assert_eq!(picked.as_deref(), Some("https://vd1.vkuservideo.net/v1/high/index.m3u8"));
    }

    #[test]
    fn parses_fmp4_segments_and_rejects_encrypted_drm() {
        let base = Url::parse("https://vd1.vkuservideo.net/v1/high/index.m3u8").unwrap();
        let media = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4.0,\nseg1.m4s\n#EXTINF:4.0,\nseg2.m4s\n";
        let parsed = parse_media_playlist(media, &base).unwrap();
        assert_eq!(parsed.init_map_url.as_deref(), Some("https://vd1.vkuservideo.net/v1/high/init.mp4"));
        assert_eq!(parsed.segment_urls.len(), 2);

        let drm = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://vd1.vkuservideo.net/key\"\nseg1.ts\n";
        assert!(parse_media_playlist(drm, &base).is_err());
    }
}
