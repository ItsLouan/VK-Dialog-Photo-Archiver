use crate::settings::AppSettings;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};
use tauri::http::{header, Method, Request, Response, StatusCode};

const MAX_NON_RANGE_BYTES: u64 = 32 * 1024 * 1024;

pub fn handle_archive_protocol(
    settings_lock: &Arc<RwLock<AppSettings>>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let raw_path = request.uri().path();
    let decoded = urlencoding::decode(raw_path).unwrap_or_else(|_| raw_path.into());
    let rel_str = decoded.trim_start_matches('/');

    if rel_str.is_empty() {
        return text_response(StatusCode::BAD_REQUEST, "Missing path");
    }

    let rel_path = Path::new(rel_str);
    let mut comp_iter = rel_path.components();
    let allowed_subroot = match comp_iter.next() {
        Some(Component::Normal(first)) if matches!(first.to_str(), Some("media" | "albums")) => {
            first.to_os_string()
        }
        _ => {
            return text_response(
                StatusCode::FORBIDDEN,
                "Only media/ and albums/ paths are accessible",
            )
        }
    };
    for comp in comp_iter {
        if !matches!(comp, Component::Normal(_)) {
            return text_response(StatusCode::FORBIDDEN, "Invalid path component");
        }
    }

    let archive_root = {
        let Ok(guard) = settings_lock.read() else {
            return text_response(StatusCode::INTERNAL_SERVER_ERROR, "Settings lock poisoned");
        };
        guard.archive_root.clone()
    };

    let Ok(canon_root) = fs::canonicalize(&archive_root) else {
        return text_response(StatusCode::NOT_FOUND, "Archive root not found");
    };
    let allowed_root = canon_root.join(&allowed_subroot);

    let full_candidate = canon_root.join(rel_path);
    let Ok(sym_meta) = fs::symlink_metadata(&full_candidate) else {
        return text_response(StatusCode::NOT_FOUND, "File not found");
    };
    if sym_meta.file_type().is_symlink() {
        return text_response(StatusCode::FORBIDDEN, "Symlinks are forbidden");
    }

    let Ok(canon_file) = fs::canonicalize(&full_candidate) else {
        return text_response(StatusCode::NOT_FOUND, "File not found");
    };
    if !canon_file.starts_with(&allowed_root) || !canon_file.is_file() {
        return text_response(StatusCode::FORBIDDEN, "Path outside allowed archive directory");
    }

    let is_head = request.method() == Method::HEAD;
    let range_hdr = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());
    serve_file_with_ranges(&canon_file, range_hdr, is_head)
}

fn serve_file_with_ranges(
    path: &PathBuf,
    range_header: Option<&str>,
    is_head: bool,
) -> Response<Vec<u8>> {
    let Ok(mut file) = File::open(path) else {
        return text_response(StatusCode::INTERNAL_SERVER_ERROR, "Unable to open file");
    };
    let Ok(meta) = file.metadata() else {
        return text_response(StatusCode::INTERNAL_SERVER_ERROR, "Unable to read metadata");
    };
    let total_len = meta.len();
    let mime = guess_mime(path);

    if let Some(range_val) = range_header {
        if let Some((start, end)) = parse_range_header(range_val, total_len) {
            let chunk_len = end.saturating_sub(start).saturating_add(1).min(8 * 1024 * 1024);
            let actual_end = start + chunk_len - 1;
            let buf = if is_head {
                Vec::new()
            } else {
                let mut b = vec![0u8; chunk_len as usize];
                if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut b).is_err() {
                    return text_response(StatusCode::INTERNAL_SERVER_ERROR, "Failed to read range");
                }
                b
            };
            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header("X-Content-Type-Options", "nosniff")
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{actual_end}/{total_len}"),
                )
                .header(header::CONTENT_LENGTH, chunk_len.to_string())
                .body(buf)
                .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "Build error"));
        }
        return Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{total_len}"))
            .header("X-Content-Type-Options", "nosniff")
            .body(Vec::new())
            .unwrap_or_else(|_| text_response(StatusCode::RANGE_NOT_SATISFIABLE, "Invalid range"));
    }

    if total_len > MAX_NON_RANGE_BYTES {
        return Response::builder()
            .status(StatusCode::PAYLOAD_TOO_LARGE)
            .header(header::ACCEPT_RANGES, "bytes")
            .header("X-Content-Type-Options", "nosniff")
            .body(b"Use Range requests for files larger than 32 MiB".to_vec())
            .unwrap_or_else(|_| text_response(StatusCode::PAYLOAD_TOO_LARGE, "Too large"));
    }

    let data = if is_head {
        Vec::new()
    } else {
        let mut d = Vec::with_capacity(total_len as usize);
        if file.read_to_end(&mut d).is_err() {
            return text_response(StatusCode::INTERNAL_SERVER_ERROR, "Failed to read file");
        }
        d
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header("X-Content-Type-Options", "nosniff")
        .header(header::CONTENT_LENGTH, total_len.to_string())
        .body(data)
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "Build error"))
}

fn parse_range_header(header_val: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let trimmed = header_val.trim();
    if trimmed.len() < 6 || !trimmed[..6].eq_ignore_ascii_case("bytes=") {
        return None;
    }
    let spec = &trimmed[6..];
    let first_range = spec.split(',').next()?.trim();
    let (start_s, end_s) = first_range.split_once('-')?;

    if start_s.is_empty() {
        let suffix_len: u64 = end_s.parse().ok()?;
        if suffix_len == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix_len);
        return Some((start, total_len - 1));
    }

    let start: u64 = start_s.parse().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.is_empty() {
        total_len - 1
    } else {
        end_s.parse::<u64>().ok()?.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("heic") | Some("heif") => "image/heic",
        Some("ogg") | Some("oga") => "audio/ogg",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("mp4") => "video/mp4",
        Some("ts") => "video/mp2t",
        Some("webm") => "video/webm",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

fn text_response(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header("X-Content-Type-Options", "nosniff")
        .body(msg.as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_byte_ranges_case_insensitively() {
        assert_eq!(parse_range_header("Bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range_header("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range_header("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range_header("bytes=1000-", 1000), None);
    }

    #[test]
    fn serves_media_and_albums_while_blocking_sqlite_db() {
        let dir = tempfile::tempdir().unwrap();
        let album_dir = dir.path().join("albums").join("owner_1").join("album_2");
        fs::create_dir_all(&album_dir).unwrap();
        fs::write(album_dir.join("photo_3.jpg"), b"jpeg-bytes").unwrap();
        fs::write(dir.path().join("archive.db"), b"secret-db").unwrap();

        let settings = Arc::new(RwLock::new(AppSettings {
            archive_root: dir.path().to_path_buf(),
            ..AppSettings::default()
        }));

        let ok_req = Request::builder()
            .uri("http://archive.localhost/albums/owner_1/album_2/photo_3.jpg")
            .body(Vec::new())
            .unwrap();
        let ok_resp = handle_archive_protocol(&settings, ok_req);
        assert_eq!(ok_resp.status(), StatusCode::OK);
        assert_eq!(ok_resp.body(), b"jpeg-bytes");

        let db_req = Request::builder()
            .uri("http://archive.localhost/archive.db")
            .body(Vec::new())
            .unwrap();
        let db_resp = handle_archive_protocol(&settings, db_req);
        assert_eq!(db_resp.status(), StatusCode::FORBIDDEN);
    }
}
