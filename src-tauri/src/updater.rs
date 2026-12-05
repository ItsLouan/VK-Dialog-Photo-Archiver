use crate::error::{redact_sensitive, AppError};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use url::Url;

const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest";
const MAX_SHA256SUMS_BYTES: usize = 1024 * 1024;
const MAX_UPDATE_BINARY_BYTES: u64 = 250 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfoDto {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub install_kind: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub sha256sums_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedUpdateDto {
    pub file_path: String,
    pub file_name: String,
    pub sha256: String,
    pub verified: bool,
    pub install_kind: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split('-').next()?.split('+').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn parse_sha256sums(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            let name = name_raw.trim_start_matches('*');
            map.insert(name.to_string(), hash.to_ascii_lowercase());
        }
    }
    map
}

pub fn is_allowed_release_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw.trim()) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    match host.as_str() {
        "github.com" => url
            .path()
            .starts_with("/ItsLouan/VK-Dialog-Photo-Archiver/releases/"),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => true,
        _ => false,
    }
}

pub fn detect_install_kind() -> &'static str {
    if let Ok(exe) = std::env::current_exe() {
        let lower = exe.to_string_lossy().to_ascii_lowercase();
        if lower.contains("appdata\\local\\vk local archiver") {
            return "setup";
        }
    }
    "portable"
}

pub fn updates_temp_dir() -> PathBuf {
    std::env::temp_dir().join("vk-local-archiver-updates")
}

fn sanitize_asset_name(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !trimmed.ends_with(".exe")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::UnsafePath("Недопустимое имя файла обновления".into()));
    }
    Ok(trimmed.to_string())
}

fn build_updater_client() -> Result<Client, AppError> {
    Client::builder()
        .user_agent("vk-local-archiver/2.2")
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| AppError::Network(redact_sensitive(&e.to_string())))
}

pub async fn check_for_updates(current_version: &str) -> Result<UpdateInfoDto, AppError> {
    let client = build_updater_client()?;
    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;

    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "GitHub API вернул HTTP {}",
            resp.status()
        )));
    }

    let release: GithubRelease = resp
        .json()
        .await
        .map_err(|e| AppError::Other(format!("Ошибка разбора ответа GitHub Releases: {e}")))?;

    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_version(current_version, &latest_version);
    let install_kind = detect_install_kind().to_string();

    let desired_suffix = if install_kind == "setup" {
        "x64-setup.exe"
    } else {
        "x64-portable.exe"
    };

    let matched_asset = release
        .assets
        .iter()
        .find(|a| a.name.ends_with(desired_suffix) && is_allowed_release_url(&a.browser_download_url));

    let sha256sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt" && is_allowed_release_url(&a.browser_download_url));

    let release_url = if is_allowed_release_url(&release.html_url) {
        release.html_url
    } else {
        "https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases".to_string()
    };

    Ok(UpdateInfoDto {
        current_version: current_version.to_string(),
        latest_version,
        update_available,
        release_url,
        release_notes: release.body.unwrap_or_default(),
        published_at: release.published_at,
        install_kind,
        asset_name: matched_asset.map(|a| a.name.clone()),
        asset_url: matched_asset.map(|a| a.browser_download_url.clone()),
        sha256sums_url: sha256sums_asset.map(|a| a.browser_download_url.clone()),
    })
}

pub async fn download_and_verify_update(
    asset_url: &str,
    asset_name: &str,
    sha256sums_url: Option<&str>,
) -> Result<DownloadedUpdateDto, AppError> {
    if !is_allowed_release_url(asset_url) {
        return Err(AppError::UnsafeUrl(
            "URL файла обновления не относится к официальным релизам GitHub".into(),
        ));
    }
    let clean_name = sanitize_asset_name(asset_name)?;
    let client = build_updater_client()?;

    let expected_hash = if let Some(sums_url) = sha256sums_url {
        if !is_allowed_release_url(sums_url) {
            return Err(AppError::UnsafeUrl(
                "URL SHA256SUMS.txt не относится к официальным релизам GitHub".into(),
            ));
        }
        let mut sums_resp = client.get(sums_url).send().await?;
        if !is_allowed_release_url(sums_resp.url().as_str()) {
            return Err(AppError::UnsafeUrl(
                "Редирект SHA256SUMS.txt ведёт на недоверенный хост".into(),
            ));
        }
        if !sums_resp.status().is_success() {
            return Err(AppError::Network(format!(
                "Не удалось скачать SHA256SUMS.txt: HTTP {}",
                sums_resp.status()
            )));
        }
        let mut buf = Vec::new();
        while let Some(chunk) = sums_resp.chunk().await? {
            if buf.len().saturating_add(chunk.len()) > MAX_SHA256SUMS_BYTES {
                return Err(AppError::Other("Файл SHA256SUMS.txt слишком большой".into()));
            }
            buf.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(buf)
            .map_err(|e| AppError::Other(format!("Некорректная кодировка SHA256SUMS.txt: {e}")))?;
        let map = parse_sha256sums(&text);
        let found = map.get(&clean_name).cloned().ok_or_else(|| {
            AppError::Other(format!(
                "Хеш для {clean_name} отсутствует в SHA256SUMS.txt"
            ))
        })?;
        Some(found)
    } else {
        None
    };

    let mut resp = client.get(asset_url).send().await?;
    if !is_allowed_release_url(resp.url().as_str()) {
        return Err(AppError::UnsafeUrl(
            "Редирект файла обновления ведёт на недоверенный хост".into(),
        ));
    }
    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "Ошибка загрузки обновления: HTTP {}",
            resp.status()
        )));
    }
    if let Some(cl) = resp.content_length() {
        if cl == 0 || cl > MAX_UPDATE_BINARY_BYTES {
            return Err(AppError::Other("Недопустимый размер файла обновления".into()));
        }
    }

    let dir = updates_temp_dir();
    fs::create_dir_all(&dir)?;
    let dest_path = dir.join(&clean_name);
    let part_path = dir.join(format!("{clean_name}.part"));

    let write_res: Result<String, AppError> = async {
        let mut file = File::create(&part_path)?;
        let mut hasher = Sha256::new();
        let mut written: u64 = 0;

        while let Some(chunk) = resp.chunk().await? {
            written = written.saturating_add(chunk.len() as u64);
            if written > MAX_UPDATE_BINARY_BYTES {
                return Err(AppError::Other("Файл обновления превышает лимит 250 МБ".into()));
            }
            file.write_all(&chunk)?;
            hasher.update(&chunk);
        }
        if written == 0 {
            return Err(AppError::Network("Загружен пустой файл обновления".into()));
        }
        file.flush()?;
        drop(file);

        let actual = hex::encode(hasher.finalize());
        if let Some(expected) = &expected_hash {
            if &actual != expected {
                return Err(AppError::Other(format!(
                    "Контрольная сумма SHA-256 не совпала! Ожидалось {expected}, получено {actual}"
                )));
            }
        }
        fs::rename(&part_path, &dest_path)?;
        Ok(actual)
    }
    .await;

    let actual_sha = match write_res {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            return Err(err);
        }
    };

    Ok(DownloadedUpdateDto {
        file_path: dest_path.to_string_lossy().to_string(),
        file_name: clean_name,
        sha256: actual_sha,
        verified: expected_hash.is_some(),
        install_kind: detect_install_kind().to_string(),
    })
}

pub fn validate_downloaded_update_path(file_path: &str) -> Result<PathBuf, AppError> {
    let base_dir = updates_temp_dir();
    fs::create_dir_all(&base_dir)?;
    let canon_base = fs::canonicalize(&base_dir)?;
    let candidate = Path::new(file_path);
    let canon_file = fs::canonicalize(candidate)?;
    if !canon_file.starts_with(&canon_base) {
        return Err(AppError::UnsafePath(
            "Файл обновления находится вне безопасного каталога загрузок".into(),
        ));
    }
    let ext_ok = canon_file
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !ext_ok || !canon_file.is_file() {
        return Err(AppError::UnsafePath(
            "Запуск разрешён только для проверенного .exe обновления".into(),
        ));
    }
    Ok(canon_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_correctly() {
        assert!(is_newer_version("2.1.1", "2.2.0"));
        assert!(is_newer_version("2.1.1", "v2.1.2"));
        assert!(!is_newer_version("2.2.0", "2.2.0"));
        assert!(!is_newer_version("2.2.0", "2.1.9"));
        assert!(!is_newer_version("2.2.0", "invalid"));
    }

    #[test]
    fn parses_sha256sums() {
        let txt = "\
81dd955bd4ffbb782ac75778cebb1f510ddb54e91a16f051ed4906a8725823bd  VK-Local-Archiver_2.1.1_x64-portable.exe
971da46e7fca0c3673509629d4ee8dd0451c60f4c9e0620bf347269c494f6041 *VK-Local-Archiver_2.1.1_x64-setup.exe
";
        let map = parse_sha256sums(txt);
        assert_eq!(
            map.get("VK-Local-Archiver_2.1.1_x64-portable.exe").map(String::as_str),
            Some("81dd955bd4ffbb782ac75778cebb1f510ddb54e91a16f051ed4906a8725823bd")
        );
        assert_eq!(
            map.get("VK-Local-Archiver_2.1.1_x64-setup.exe").map(String::as_str),
            Some("971da46e7fca0c3673509629d4ee8dd0451c60f4c9e0620bf347269c494f6041")
        );
    }

    #[test]
    fn validates_release_urls() {
        assert!(is_allowed_release_url(
            "https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/download/v2.1.1/VK-Local-Archiver_2.1.1_x64-setup.exe"
        ));
        assert!(is_allowed_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/123"
        ));
        assert!(is_allowed_release_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!is_allowed_release_url(
            "http://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/download/v2.1.1/file.exe"
        ));
        assert!(!is_allowed_release_url(
            "https://github.com/OtherUser/OtherRepo/releases/download/v1.0/file.exe"
        ));
        assert!(!is_allowed_release_url("https://evil.example/payload.exe"));
    }
}
