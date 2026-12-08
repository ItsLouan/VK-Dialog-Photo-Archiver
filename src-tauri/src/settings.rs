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

fn legacy_project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("io.github", "ItsLouan", "VKLocalArchiver")
}

fn primary_project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("io.github", "ItsLouan", "VKArchive")
}

pub fn resolve_default_archive_root(v3_archive: PathBuf, v2_archive: Option<PathBuf>) -> PathBuf {
    if !v3_archive.join("archive.db").exists() {
        if let Some(legacy) = v2_archive {
            if legacy.join("archive.db").exists() {
                return legacy;
            }
        }
    }
    v3_archive
}

pub fn default_archive_root() -> PathBuf {
    let legacy_archive = legacy_project_dirs().map(|d| d.data_local_dir().join("archive"));
    if let Some(dirs) = primary_project_dirs() {
        let v3_archive = dirs.data_local_dir().join("archive");
        return resolve_default_archive_root(v3_archive, legacy_archive);
    }
    if let Some(user_dirs) = UserDirs::new() {
        if let Some(docs) = user_dirs.document_dir() {
            return resolve_default_archive_root(
                docs.join("VK Archive"),
                Some(docs.join("VK Local Archiver")),
            );
        }
        return resolve_default_archive_root(
            user_dirs.home_dir().join("VK Archive"),
            Some(user_dirs.home_dir().join("VK Local Archiver")),
        );
    }
    PathBuf::from("VK Archive")
}

pub fn settings_file_path() -> Result<PathBuf, AppError> {
    let dirs = primary_project_dirs()
        .ok_or_else(|| AppError::Other("Unable to locate OS config directory".into()))?;
    Ok(dirs.config_dir().join("settings.json"))
}

fn legacy_settings_file_path() -> Option<PathBuf> {
    legacy_project_dirs().map(|d| d.config_dir().join("settings.json"))
}

pub fn migrate_or_load_settings(
    v3_cfg: &Path,
    v2_cfg: Option<&Path>,
    default_archive: PathBuf,
) -> Result<AppSettings, AppError> {
    if v3_cfg.exists() {
        return load_settings_from_path(v3_cfg);
    }
    if let Some(legacy) = v2_cfg {
        if legacy.exists() {
            let loaded = load_settings_from_path(legacy)?;
            let _ = save_settings_to_path(v3_cfg, &loaded);
            return Ok(loaded);
        }
    }
    Ok(AppSettings {
        archive_root: default_archive,
        ..AppSettings::default()
    }
    .normalized())
}

pub fn load_settings() -> AppSettings {
    let Ok(v3_path) = settings_file_path() else {
        return AppSettings::default();
    };
    let legacy_path = legacy_settings_file_path();
    migrate_or_load_settings(&v3_path, legacy_path.as_deref(), default_archive_root())
        .unwrap_or_default()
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

    #[test]
    fn seamlessly_migrates_v2_settings_and_preserves_legacy_archive_root() {
        let dir = tempdir().unwrap();
        let v2_archive = dir.path().join("v2_archive");
        let v3_archive = dir.path().join("v3_archive");
        fs::create_dir_all(&v2_archive).unwrap();
        fs::write(v2_archive.join("archive.db"), b"sqlite").unwrap();

        // 1. Default archive root preserves existing v2 archive.db without moving gigabytes
        let resolved = resolve_default_archive_root(v3_archive.clone(), Some(v2_archive.clone()));
        assert_eq!(resolved, v2_archive);

        // 2. Legacy v2 settings.json is automatically migrated to v3 settings.json
        let v2_cfg = dir.path().join("v2_config").join("settings.json");
        let v3_cfg = dir.path().join("v3_config").join("settings.json");
        let custom_archive = dir.path().join("custom_vk_data");
        save_settings_to_path(
            &v2_cfg,
            &AppSettings {
                archive_root: custom_archive.clone(),
                download_workers: 6,
                max_file_size_mb: 1024,
                theme: "monokai-pink".into(),
                remember_token: true,
                enabled_media_types: vec!["photo".into()],
                convert_heic_to_jpg: true,
                keep_original_heic: true,
                auto_check_updates: true,
            },
        )
        .unwrap();

        let migrated = migrate_or_load_settings(&v3_cfg, Some(&v2_cfg), v3_archive).unwrap();
        assert_eq!(migrated.archive_root, custom_archive);
        assert_eq!(migrated.download_workers, 6);
        assert_eq!(migrated.theme, "monokai-pink");
        assert!(migrated.remember_token);
        assert!(v3_cfg.exists());
    }
}
