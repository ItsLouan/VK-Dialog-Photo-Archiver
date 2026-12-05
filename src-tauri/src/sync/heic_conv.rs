use crate::error::AppError;
use image::codecs::jpeg::JpegEncoder;
use image::ColorType;
use sha2::{Digest, Sha256};
use std::fs::{self, File, FileTimes};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone)]
pub struct HeicConversionResult {
    pub jpg_path: PathBuf,
    pub sha256: String,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
}

const HEIC_BRANDS: &[&[u8; 4]] = &[b"heic", b"heix", b"hevc", b"hevx", b"mif1", b"msf1"];

/// Detects HEIC/HEIF by extension or ISO BMFF `ftyp` box brand magic bytes.
pub fn is_heic_file(ext: Option<&str>, title: Option<&str>, header_bytes: &[u8]) -> bool {
    if let Some(e) = ext {
        let lower = e.trim().to_ascii_lowercase();
        if lower == "heic" || lower == "heif" {
            return true;
        }
    }
    if let Some(t) = title {
        let lower = t.trim().to_ascii_lowercase();
        if lower.ends_with(".heic") || lower.ends_with(".heif") {
            return true;
        }
    }
    if header_bytes.len() >= 12 && &header_bytes[4..8] == b"ftyp" {
        let major = &header_bytes[8..12];
        if HEIC_BRANDS.iter().any(|b| b.as_slice() == major) {
            return true;
        }
    }
    false
}

/// Decodes a downloaded HEIC file in pure Rust (`heic-rs`) and atomically writes a JPEG (`quality = 92`).
const MAX_HEIC_INPUT_BYTES: u64 = 100 * 1024 * 1024;
const MAX_HEIC_PIXELS: u64 = 100_000_000;

pub fn convert_heic_to_jpg_atomic(
    heic_path: &Path,
    mtime_unix: Option<i64>,
    keep_original: bool,
) -> Result<HeicConversionResult, AppError> {
    let input_len = fs::metadata(heic_path)?.len();
    if input_len == 0 || input_len > MAX_HEIC_INPUT_BYTES {
        return Err(AppError::Other(format!(
            "Недопустимый размер HEIC файла: {input_len} байт"
        )));
    }

    let raw_bytes = fs::read(heic_path)?;
    let decoded = heic_rs::decode(&raw_bytes, &heic_rs::DecodeOptions::default())
        .map_err(|e| AppError::Other(format!("Ошибка декодирования HEIC: {e}")))?;

    let width = decoded.width;
    let height = decoded.height;
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || pixels > MAX_HEIC_PIXELS {
        return Err(AppError::Other(format!(
            "Недопустимое разрешение HEIC: {width}x{height}"
        )));
    }

    let jpg_path = heic_path.with_extension("jpg");
    let part_path = PathBuf::from(format!("{}.part", jpg_path.display()));

    let write_res: Result<(i64, String), AppError> = (|| {
        {
            let file = File::create(&part_path)?;
            let mut writer = BufWriter::new(file);
            let mut encoder = JpegEncoder::new_with_quality(&mut writer, 92);
            encoder
                .encode(&decoded.data, width, height, ColorType::Rgb8.into())
                .map_err(|e| AppError::Other(format!("Ошибка кодирования JPEG: {e}")))?;
        }

        if let Some(ts) = mtime_unix.filter(|&d| d > 0) {
            if let Ok(f) = File::options().write(true).open(&part_path) {
                let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(ts as u64);
                let _ = f.set_times(FileTimes::new().set_modified(mtime));
            }
        }

        let meta = fs::metadata(&part_path)?;
        let size_bytes = meta.len() as i64;
        let sha256 = compute_sha256_file(&part_path)?;
        fs::rename(&part_path, &jpg_path)?;
        Ok((size_bytes, sha256))
    })();

    let (size_bytes, sha256) = match write_res {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            return Err(err);
        }
    };

    if !keep_original && heic_path != jpg_path {
        let _ = fs::remove_file(heic_path);
    }

    Ok(HeicConversionResult {
        jpg_path,
        sha256,
        size_bytes,
        width: i64::from(width),
        height: i64::from(height),
    })
}

fn compute_sha256_file(path: &Path) -> Result<String, AppError> {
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
    use tempfile::tempdir;

    #[test]
    fn detects_heic_by_extension_title_and_magic_bytes() {
        assert!(is_heic_file(Some("heic"), None, &[]));
        assert!(is_heic_file(Some("HEIF"), None, &[]));
        assert!(is_heic_file(None, Some("IMG_1234.HEIC"), &[]));
        assert!(is_heic_file(None, None, b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00"));
        assert!(is_heic_file(None, None, b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00"));
        assert!(!is_heic_file(Some("pdf"), Some("doc.pdf"), b"%PDF-1.7"));
    }

    #[test]
    fn fails_gracefully_on_corrupted_heic_without_leaking_part_files() {
        let dir = tempdir().unwrap();
        let bad_heic = dir.path().join("bad.heic");
        fs::write(&bad_heic, b"not-a-valid-heic").unwrap();

        let res = convert_heic_to_jpg_atomic(&bad_heic, None, true);
        assert!(res.is_err());
        assert!(bad_heic.exists());
        assert!(!dir.path().join("bad.jpg.part").exists());
    }
}
