use crate::error::{redact_sensitive, AppError};
use directories::ProjectDirs;
use reqwest::redirect::Policy;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use url::Url;

const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/ItsLouan/VK-Archive/releases/latest";
const MAX_SHA256SUMS_BYTES: usize = 1024 * 1024;
const MAX_UPDATE_BINARY_BYTES: u64 = 250 * 1024 * 1024;

static VERIFIED_UPDATES: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();

fn verified_updates_registry() -> &'static Mutex<HashMap<PathBuf, String>> {
    VERIFIED_UPDATES.get_or_init(|| Mutex::new(HashMap::new()))
}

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

#[derive(Debug, Clone, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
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

/// Validates initial release URLs supplied via IPC: must point strictly to this repository's
/// GitHub Releases path over HTTPS without credentials or custom ports.
pub fn is_allowed_release_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw.trim()) else {
        return false;
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    host == "github.com"
        && (url.path().starts_with("/ItsLouan/VK-Archive/releases/")
            || url
                .path()
                .starts_with("/ItsLouan/VK-Dialog-Photo-Archiver/releases/"))
}

/// Validates redirect target URLs during GitHub Release asset download.
fn is_allowed_redirect_url(url: &Url) -> bool {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    match host.as_str() {
        "github.com" => {
            url.path().starts_with("/ItsLouan/VK-Archive/releases/")
                || url
                    .path()
                    .starts_with("/ItsLouan/VK-Dialog-Photo-Archiver/releases/")
        }
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => true,
        _ => false,
    }
}

pub fn detect_install_kind() -> &'static str {
    match std::env::consts::OS {
        "windows" => {
            if let Ok(exe) = std::env::current_exe() {
                let lower = exe.to_string_lossy().to_ascii_lowercase();
                if lower.contains("appdata\\local\\vk archive")
                    || lower.contains("appdata\\local\\vk local archiver")
                    || lower.contains("program files\\vk archive")
                {
                    return "setup";
                }
            }
            "portable"
        }
        "macos" => "dmg",
        "linux" => {
            if std::env::var_os("APPIMAGE").is_some() {
                "appimage"
            } else {
                "deb"
            }
        }
        _ => "portable",
    }
}

pub fn select_release_asset<'a>(
    assets: &'a [GithubAsset],
    os: &str,
    arch: &str,
    install_kind: &str,
) -> Option<&'a GithubAsset> {
    let valid_assets: Vec<&GithubAsset> = assets
        .iter()
        .filter(|a| is_allowed_release_url(&a.browser_download_url))
        .collect();

    match os {
        "windows" => {
            let suffix = if install_kind == "setup" {
                "x64-setup.exe"
            } else {
                "x64-portable.exe"
            };
            valid_assets
                .into_iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(suffix))
        }
        "macos" => {
            let preferred_arch = if arch == "aarch64" {
                "aarch64.dmg"
            } else {
                "x64.dmg"
            };
            valid_assets
                .iter()
                .copied()
                .find(|a| a.name.to_ascii_lowercase().ends_with(preferred_arch))
                .or_else(|| {
                    valid_assets
                        .into_iter()
                        .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
                })
        }
        "linux" => {
            let preferred_ext = if install_kind == "appimage" {
                ".appimage"
            } else {
                ".deb"
            };
            valid_assets
                .iter()
                .copied()
                .find(|a| a.name.to_ascii_lowercase().ends_with(preferred_ext))
                .or_else(|| {
                    valid_assets.into_iter().find(|a| {
                        let lower = a.name.to_ascii_lowercase();
                        lower.ends_with(".appimage") || lower.ends_with(".deb")
                    })
                })
        }
        _ => None,
    }
}

pub fn updates_temp_dir() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("io.github", "ItsLouan", "VKArchive") {
        return dirs.cache_dir().join("updates");
    }
    std::env::temp_dir().join("vk-archive-updates")
}

fn ensure_private_updates_dir() -> Result<PathBuf, AppError> {
    let dir = updates_temp_dir();
    fs::create_dir_all(&dir)?;
    let meta = fs::symlink_metadata(&dir)?;
    if meta.file_type().is_symlink() {
        return Err(AppError::UnsafePath(
            "Каталог обновлений не может быть символической ссылкой".into(),
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

fn has_allowed_update_extension(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".exe")
        || lower.ends_with(".dmg")
        || lower.ends_with(".appimage")
        || lower.ends_with(".deb")
}

fn sanitize_asset_name(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !has_allowed_update_extension(trimmed)
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::UnsafePath(
            "Недопустимое имя файла обновления".into(),
        ));
    }
    Ok(trimmed.to_string())
}

fn build_updater_client() -> Result<Client, AppError> {
    let redirect_policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many redirects");
        }
        if is_allowed_redirect_url(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("Blocked redirect to untrusted update host")
        }
    });

    Client::builder()
        .user_agent("vk-archive/3.0")
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .redirect(redirect_policy)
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

    let matched_asset = select_release_asset(
        &release.assets,
        std::env::consts::OS,
        std::env::consts::ARCH,
        &install_kind,
    );

    let sha256sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt" && is_allowed_release_url(&a.browser_download_url));

    let release_url = if is_allowed_release_url(&release.html_url) {
        release.html_url
    } else {
        "https://github.com/ItsLouan/VK-Archive/releases".to_string()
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
            "URL файла обновления не относится к официальным релизам репозитория".into(),
        ));
    }
    let sums_url = sha256sums_url.filter(|s| !s.trim().is_empty()).ok_or_else(|| {
        AppError::Other(
            "В релизе отсутствует файл контрольных сумм SHA256SUMS.txt — скачайте обновление вручную со страницы релиза".into(),
        )
    })?;
    if !is_allowed_release_url(sums_url) {
        return Err(AppError::UnsafeUrl(
            "URL SHA256SUMS.txt не относится к официальным релизам репозитория".into(),
        ));
    }

    let clean_name = sanitize_asset_name(asset_name)?;
    let client = build_updater_client()?;

    let mut sums_resp = client.get(sums_url).send().await?;
    if !is_allowed_redirect_url(sums_resp.url()) {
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
    let expected_hash = map.get(&clean_name).cloned().ok_or_else(|| {
        AppError::Other(format!(
            "Хеш для {clean_name} отсутствует в SHA256SUMS.txt"
        ))
    })?;

    let mut resp = client.get(asset_url).send().await?;
    if !is_allowed_redirect_url(resp.url()) {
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

    let dir = ensure_private_updates_dir()?;
    let dest_path = dir.join(&clean_name);
    let part_path = dir.join(format!("{clean_name}.part"));
    let _ = fs::remove_file(&part_path);

    let write_res: Result<String, AppError> = async {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)?;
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
        if actual != expected_hash {
            return Err(AppError::Other(format!(
                "Контрольная сумма SHA-256 не совпала! Ожидалось {expected_hash}, получено {actual}"
            )));
        }
        if let Ok(sym) = fs::symlink_metadata(&dest_path) {
            if sym.file_type().is_symlink() {
                let _ = fs::remove_file(&dest_path);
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

    if let Ok(canon_dest) = fs::canonicalize(&dest_path) {
        if let Ok(mut guard) = verified_updates_registry().lock() {
            guard.insert(canon_dest, actual_sha.clone());
        }
    }

    Ok(DownloadedUpdateDto {
        file_path: dest_path.to_string_lossy().to_string(),
        file_name: clean_name,
        sha256: actual_sha,
        verified: true,
        install_kind: detect_install_kind().to_string(),
    })
}

fn compute_sha256_file(path: &Path) -> Result<String, AppError> {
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

pub fn validate_downloaded_update_path(file_path: &str) -> Result<PathBuf, AppError> {
    let base_dir = ensure_private_updates_dir()?;
    let canon_base = fs::canonicalize(&base_dir)?;
    let candidate = Path::new(file_path);
    let sym = fs::symlink_metadata(candidate)?;
    if sym.file_type().is_symlink() {
        return Err(AppError::UnsafePath(
            "Символические ссылки запрещены для файлов обновления".into(),
        ));
    }
    let canon_file = fs::canonicalize(candidate)?;
    if !canon_file.starts_with(&canon_base) {
        return Err(AppError::UnsafePath(
            "Файл обновления находится вне безопасного каталога загрузок".into(),
        ));
    }
    let name_ok = canon_file
        .file_name()
        .and_then(|n| n.to_str())
        .map(has_allowed_update_extension)
        .unwrap_or(false);
    if !name_ok || !canon_file.is_file() {
        return Err(AppError::UnsafePath(
            "Запуск разрешён только для проверенного установочного файла обновления".into(),
        ));
    }

    let expected_sha = verified_updates_registry()
        .lock()
        .ok()
        .and_then(|g| g.get(&canon_file).cloned())
        .ok_or_else(|| {
            AppError::UnsafePath(
                "Файл обновления не прошёл проверку SHA-256 в текущей сессии".into(),
            )
        })?;
    let current_sha = compute_sha256_file(&canon_file)?;
    if current_sha != expected_sha {
        return Err(AppError::UnsafePath(
            "Контрольная сумма файла обновления изменилась перед запуском".into(),
        ));
    }

    Ok(canon_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_correctly() {
        assert!(is_newer_version("2.2.1", "3.0.0"));
        assert!(is_newer_version("2.1.1", "v2.1.2"));
        assert!(!is_newer_version("3.0.0", "3.0.0"));
        assert!(!is_newer_version("3.0.0", "2.2.1"));
        assert!(!is_newer_version("2.2.0", "invalid"));
    }

    #[test]
    fn parses_sha256sums() {
        let txt = "\
81dd955bd4ffbb782ac75778cebb1f510ddb54e91a16f051ed4906a8725823bd  VK-Archive_3.0.0_x64-portable.exe
971da46e7fca0c3673509629d4ee8dd0451c60f4c9e0620bf347269c494f6041 *VK-Archive_3.0.0_aarch64.dmg
";
        let map = parse_sha256sums(txt);
        assert_eq!(
            map.get("VK-Archive_3.0.0_x64-portable.exe").map(String::as_str),
            Some("81dd955bd4ffbb782ac75778cebb1f510ddb54e91a16f051ed4906a8725823bd")
        );
        assert_eq!(
            map.get("VK-Archive_3.0.0_aarch64.dmg").map(String::as_str),
            Some("971da46e7fca0c3673509629d4ee8dd0451c60f4c9e0620bf347269c494f6041")
        );
    }

    #[test]
    fn selects_cross_platform_release_assets() {
        let base = "https://github.com/ItsLouan/VK-Archive/releases/download/v3.0.2";
        let assets = vec![
            GithubAsset {
                name: "VK-Archive_3.0.0_x64-setup.exe".into(),
                browser_download_url: format!("{base}/VK-Archive_3.0.0_x64-setup.exe"),
            },
            GithubAsset {
                name: "VK-Archive_3.0.0_x64-portable.exe".into(),
                browser_download_url: format!("{base}/VK-Archive_3.0.0_x64-portable.exe"),
            },
            GithubAsset {
                name: "VK-Archive_3.0.0_aarch64.dmg".into(),
                browser_download_url: format!("{base}/VK-Archive_3.0.0_aarch64.dmg"),
            },
            GithubAsset {
                name: "VK-Archive_3.0.0_amd64.AppImage".into(),
                browser_download_url: format!("{base}/VK-Archive_3.0.0_amd64.AppImage"),
            },
            GithubAsset {
                name: "VK-Archive_3.0.0_amd64.deb".into(),
                browser_download_url: format!("{base}/VK-Archive_3.0.0_amd64.deb"),
            },
        ];

        assert_eq!(
            select_release_asset(&assets, "windows", "x86_64", "setup").map(|a| a.name.as_str()),
            Some("VK-Archive_3.0.0_x64-setup.exe")
        );
        assert_eq!(
            select_release_asset(&assets, "windows", "x86_64", "portable").map(|a| a.name.as_str()),
            Some("VK-Archive_3.0.0_x64-portable.exe")
        );
        assert_eq!(
            select_release_asset(&assets, "macos", "aarch64", "dmg").map(|a| a.name.as_str()),
            Some("VK-Archive_3.0.0_aarch64.dmg")
        );
        assert_eq!(
            select_release_asset(&assets, "linux", "x86_64", "appimage").map(|a| a.name.as_str()),
            Some("VK-Archive_3.0.0_amd64.AppImage")
        );
        assert_eq!(
            select_release_asset(&assets, "linux", "x86_64", "deb").map(|a| a.name.as_str()),
            Some("VK-Archive_3.0.0_amd64.deb")
        );
        assert!(sanitize_asset_name("VK-Archive_3.0.0_aarch64.dmg").is_ok());
        assert!(sanitize_asset_name("VK-Archive_3.0.0_amd64.AppImage").is_ok());
        assert!(sanitize_asset_name("VK-Archive_3.0.0_amd64.deb").is_ok());
        assert!(sanitize_asset_name("../evil.exe").is_err());
    }

    #[test]
    fn validates_initial_and_redirect_release_urls() {
        assert!(is_allowed_release_url(
            "https://github.com/ItsLouan/VK-Archive/releases/download/v3.0.2/VK-Archive_3.0.2_x64-setup.exe"
        ));
        // Shared GitHub CDN domains are ONLY permitted as redirect targets, never as initial IPC URLs
        assert!(!is_allowed_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/123"
        ));
        assert!(is_allowed_redirect_url(
            &Url::parse("https://objects.githubusercontent.com/github-production-release-asset-2e65be/123").unwrap()
        ));
        assert!(is_allowed_redirect_url(
            &Url::parse("https://release-assets.githubusercontent.com/github-production-release-asset/123").unwrap()
        ));
        assert!(!is_allowed_release_url(
            "https://github.com:8443/ItsLouan/VK-Archive/releases/download/v3.0.2/file.exe"
        ));
        assert!(!is_allowed_release_url(
            "http://github.com/ItsLouan/VK-Archive/releases/download/v3.0.2/file.exe"
        ));
        assert!(!is_allowed_release_url(
            "https://github.com/OtherUser/OtherRepo/releases/download/v1.0/file.exe"
        ));
        assert!(!is_allowed_release_url("https://evil.example/payload.exe"));
    }
}
