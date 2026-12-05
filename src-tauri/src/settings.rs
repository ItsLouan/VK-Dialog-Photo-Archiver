use crate::error::AppError;
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_MEDIA_TYPES: &[&str] = &[
    "photo",
    "audio_message",
    "doc",
    "video",
    "audio",
    "graffiti",
    "sticker",
];

pub const VALID_THEMES: &[&str] = &[
    "dark",
    "light",
    "monokai",
    "monokai-pink",
    "dracula",
    "nord",
    "tokyo-night",
    "catppuccin",
    "gruvbox",
    "solarized-light",
];

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub archive_root: PathBuf,
    pub download_workers: usize,
    pub max_file_size_mb: u64,
    pub theme: String,
    pub remember_token: bool,
    pub enabled_media_types: Vec<String>,
    #[serde(default = "default_true")]
    pub convert_heic_to_jpg: bool,
    #[serde(default = "default_true")]
    pub keep_original_heic: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            archive_root: default_archive_root(),
            download_workers: 4,
            max_file_size_mb: 500,
            theme: "dark".to_string(),
            remember_token: false,
            enabled_media_types: DEFAULT_MEDIA_TYPES.iter().map(|s| (*s).to_string()).collect(),
            convert_heic_to_jpg: true,
            keep_original_heic: true,
            auto_check_updates: true,
        }
    }
}

impl AppSettings {
    pub fn normalized(mut self) -> Self {
        self.download_workers = self.download_workers.clamp(1, 8);
        self.max_file_size_mb = self.max_file_size_mb.clamp(10, 4096);
        if !VALID_THEMES.contains(&self.theme.as_str()) {
            self.theme = "dark".to_string();
        }
        if self.archive_root.as_os_str().is_empty() {
            self.archive_root = default_archive_root();
        }
        self
    }

    pub fn db_path(&self) -> PathBuf {
        self.archive_root.join("archive.db")
    }
}

pub fn default_archive_root() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("io.github", "ItsLouan", "VKLocalArchiver") {
        return dirs.data_local_dir().join("archive");
    }
    if let Some(user_dirs) = UserDirs::new() {
        if let Some(docs) = user_dirs.document_dir() {
            return docs.join("VK Local Archiver");
        }
        return user_dirs.home_dir().join("VK Local Archiver");
    }
    PathBuf::from("VK Local Archiver")
}

pub fn settings_file_path() -> Result<PathBuf, AppError> {
    let dirs = ProjectDirs::from("io.github", "ItsLouan", "VKLocalArchiver")
        .ok_or_else(|| AppError::Other("Unable to locate OS config directory".into()))?;
    Ok(dirs.config_dir().join("settings.json"))
}

pub fn load_settings() -> AppSettings {
    let Ok(path) = settings_file_path() else {
        return AppSettings::default();
    };
    load_settings_from_path(&path).unwrap_or_default()
}

pub fn load_settings_from_path(path: &Path) -> Result<AppSettings, AppError> {
    if !path.exists() {
        return Ok(AppSettings::default());
    }
    let raw = fs::read_to_string(path)?;
    let parsed: AppSettings = serde_json::from_str(&raw)
        .map_err(|e| AppError::Other(format!("Invalid settings JSON: {e}")))?;
    Ok(parsed.normalized())
}

pub fn save_settings(settings: &AppSettings) -> Result<AppSettings, AppError> {
    let path = settings_file_path()?;
    save_settings_to_path(&path, settings)
}

pub fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<AppSettings, AppError> {
    let clean = settings.clone().normalized();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir_all(&clean.archive_root)?;
    let tmp = path.with_extension("json.part");
    let data = serde_json::to_string_pretty(&clean)
        .map_err(|e| AppError::Other(format!("Failed to serialize settings: {e}")))?;
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn settings_clamp_and_roundtrip() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("settings.json");
        let archive_dir = dir.path().join("archive");
        let input = AppSettings {
            archive_root: archive_dir.clone(),
            download_workers: 99,
            max_file_size_mb: 1,
            theme: "neon".into(),
            remember_token: true,
            enabled_media_types: vec!["photo".into(), "audio_message".into()],
            convert_heic_to_jpg: true,
            keep_original_heic: false,
            auto_check_updates: false,
        };
        let saved = save_settings_to_path(&cfg_path, &input).unwrap();
        assert_eq!(saved.download_workers, 8);
        assert_eq!(saved.max_file_size_mb, 10);
        assert_eq!(saved.theme, "dark");
        assert!(archive_dir.exists());

        let loaded = load_settings_from_path(&cfg_path).unwrap();
        assert_eq!(loaded.archive_root, archive_dir);
        assert!(loaded.remember_token);
        assert!(loaded.convert_heic_to_jpg);
        assert!(!loaded.keep_original_heic);
        assert!(!loaded.auto_check_updates);

        let mut monokai_cfg = loaded;
        monokai_cfg.theme = "monokai".into();
        let saved_monokai = save_settings_to_path(&cfg_path, &monokai_cfg).unwrap();
        assert_eq!(saved_monokai.theme, "monokai");

        monokai_cfg.theme = "monokai-pink".into();
        let saved_pink = save_settings_to_path(&cfg_path, &monokai_cfg).unwrap();
        assert_eq!(saved_pink.theme, "monokai-pink");
    }

    #[test]
    fn loads_v20_settings_with_heic_defaults() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("settings.json");
        let v20_json = r#"{
            "archiveRoot": "C:\\Temp\\vk",
            "downloadWorkers": 4,
            "maxFileSizeMb": 500,
            "theme": "dark",
            "rememberToken": false,
            "enabledMediaTypes": ["photo", "doc"]
        }"#;
        fs::write(&cfg_path, v20_json).unwrap();
        let loaded = load_settings_from_path(&cfg_path).unwrap();
        assert!(loaded.convert_heic_to_jpg);
        assert!(loaded.keep_original_heic);
        assert!(loaded.auto_check_updates);
    }
}
