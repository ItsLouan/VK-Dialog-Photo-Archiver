use crate::auth::bridge::{AuthBridgeManager, AuthBridgeSessionDto};
use crate::auth::{extract_token, AuthManager, AuthStatusDto};
use crate::db::albums::{AlbumPhotoDto, ArchivedAlbumDto, DuplicatesReportDto};
use crate::db::analytics::DialogAnalyticsDto;
use crate::db::queries::{
    ExportResult, MessageDto, PeerRecord, SearchHitDto, SearchQuery, VoiceFilter,
    VoiceMessageItemDto,
};
use crate::db::Database;
use crate::error::{AppError, SerializedError};
use crate::importer::vk_zip::{import_vk_archive_zip, ImportSummary};
use crate::settings::{save_settings, AppSettings};
use crate::sync::engine::{
    StartAlbumSyncRequest, StartSyncRequest, SyncEngine, SyncProgressEvent,
};
use crate::updater::{
    check_for_updates, detect_install_kind, download_and_verify_update,
    validate_downloaded_update_path, DownloadedUpdateDto, UpdateInfoDto,
};
use crate::vk::client::VkApiClient;
use crate::vk::types::{ConversationsPage, VkAlbumsListResponse};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub settings: Arc<RwLock<AppSettings>>,
    pub db: Arc<RwLock<Database>>,
    pub auth: AuthManager,
    pub bridge: AuthBridgeManager,
    pub vk: VkApiClient,
    pub sync: SyncEngine,
}

fn db_snapshot(state: &State<'_, AppState>) -> Result<Database, SerializedError> {
    state
        .db
        .read()
        .map(|g| g.clone())
        .map_err(|_| AppError::Database("DB lock poisoned".into()).into())
}

fn settings_snapshot(state: &State<'_, AppState>) -> Result<AppSettings, SerializedError> {
    state
        .settings
        .read()
        .map(|g| g.clone())
        .map_err(|_| AppError::Other("Settings lock poisoned".into()).into())
}

#[tauri::command]
pub async fn auth_get_status(state: State<'_, AppState>) -> Result<AuthStatusDto, SerializedError> {
    Ok(state.auth.status().await)
}

#[tauri::command]
pub async fn auth_restore_from_keychain(
    state: State<'_, AppState>,
) -> Result<AuthStatusDto, SerializedError> {
    let settings = settings_snapshot(&state)?;
    if !settings.remember_token {
        return Ok(state.auth.status().await);
    }
    let Some(token) = state.auth.load_from_keychain().await? else {
        return Ok(state.auth.status().await);
    };
    match state.vk.get_current_user(&token).await {
        Ok(profile) => {
            let caps = state.vk.check_messages_access(&token).await;
            state
                .auth
                .set_session(token, Some(profile), true, caps)
                .await
                .map_err(Into::into)
        }
        Err(_) => {
            // Token revoked/expired -> stay unauthenticated without crashing startup
            Ok(state.auth.status().await)
        }
    }
}

#[tauri::command]
pub async fn auth_login_token(
    state: State<'_, AppState>,
    raw_input: String,
    remember: bool,
) -> Result<AuthStatusDto, SerializedError> {
    let token = extract_token(&raw_input)?;
    let profile = state.vk.get_current_user(&token).await?;
    let caps = state.vk.check_messages_access(&token).await;
    let status = state
        .auth
        .set_session(token, Some(profile), remember, caps)
        .await?;

    let mut s = settings_snapshot(&state)?;
    s.remember_token = remember;
    let saved = save_settings(&s)?;
    if let Ok(mut guard) = state.settings.write() {
        *guard = saved;
    }

    Ok(status)
}

#[tauri::command]
pub async fn auth_check_permissions(
    state: State<'_, AppState>,
) -> Result<AuthStatusDto, SerializedError> {
    let token = state.auth.get_token().await?;
    let caps = state.vk.check_messages_access(&token).await;
    Ok(state.auth.update_capabilities(caps).await)
}

#[tauri::command]
pub async fn auth_logout(state: State<'_, AppState>) -> Result<AuthStatusDto, SerializedError> {
    state.sync.stop().await;
    let status = state.auth.logout().await?;
    let mut s = settings_snapshot(&state)?;
    s.remember_token = false;
    let saved = save_settings(&s)?;
    if let Ok(mut guard) = state.settings.write() {
        *guard = saved;
    }
    Ok(status)
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Result<AppSettings, SerializedError> {
    settings_snapshot(&state)
}

#[tauri::command]
pub async fn settings_update(
    state: State<'_, AppState>,
    new_settings: AppSettings,
) -> Result<AppSettings, SerializedError> {
    let old = settings_snapshot(&state)?;
    let saved = save_settings(&new_settings)?;

    if old.archive_root != saved.archive_root {
        let new_db = Database::open(&saved.db_path())?;
        if let Ok(mut db_guard) = state.db.write() {
            *db_guard = new_db;
        }
    }

    if let Ok(mut guard) = state.settings.write() {
        *guard = saved.clone();
    }
    Ok(saved)
}

#[tauri::command]
pub async fn archive_open_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    subpath: Option<String>,
) -> Result<(), SerializedError> {
    let settings = settings_snapshot(&state)?;
    let canon_root = fs::canonicalize(&settings.archive_root)
        .map_err(|e| AppError::Io(format!("Папка архива не найдена: {e}")))?;

    let target = match subpath {
        Some(rel) if !rel.trim().is_empty() => {
            let p = canon_root.join(rel.trim_start_matches(['/', '\\']));
            let sym = fs::symlink_metadata(&p).map_err(AppError::from)?;
            if sym.file_type().is_symlink() {
                return Err(AppError::UnsafePath("Запрещено открывать симлинки".into()).into());
            }
            let canon = fs::canonicalize(&p).map_err(AppError::from)?;
            if !canon.starts_with(&canon_root) {
                return Err(AppError::UnsafePath("Путь выходит за границы архива".into()).into());
            }
            canon
        }
        _ => canon_root,
    };

    if !target.is_dir() {
        return Err(AppError::UnsafePath("Указанный путь не является папкой".into()).into());
    }

    app.opener()
        .open_path(target.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| AppError::Other(format!("Не удалось открыть папку: {e}")).into())
}

#[tauri::command]
pub async fn vk_list_conversations(
    state: State<'_, AppState>,
    offset: i64,
    count: i64,
) -> Result<ConversationsPage, SerializedError> {
    let token = state.auth.get_token().await?;
    state
        .vk
        .get_conversations(&token, offset, count)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn vk_resolve_peer(
    state: State<'_, AppState>,
    peer_id: i64,
) -> Result<PeerRecord, SerializedError> {
    let token = state.auth.get_token().await?;
    let peer = state.vk.resolve_peer(&token, peer_id).await?;
    let db = db_snapshot(&state)?;
    db.upsert_peer(&peer)?;
    Ok(peer)
}

#[tauri::command]
pub async fn vk_list_photo_albums(
    state: State<'_, AppState>,
    owner_input: Option<String>,
) -> Result<VkAlbumsListResponse, SerializedError> {
    let token = state.auth.get_token().await?;
    state
        .vk
        .list_photo_albums(&token, owner_input.as_deref())
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn sync_albums_start(
    app: AppHandle,
    state: State<'_, AppState>,
    req: StartAlbumSyncRequest,
) -> Result<(), SerializedError> {
    let db = db_snapshot(&state)?;
    let settings = settings_snapshot(&state)?;
    state
        .sync
        .start_albums(app, state.auth.clone(), state.vk.clone(), db, settings, req)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn archive_list_albums(
    state: State<'_, AppState>,
) -> Result<Vec<ArchivedAlbumDto>, SerializedError> {
    let db = db_snapshot(&state)?;
    db.list_archived_albums().map_err(Into::into)
}

#[tauri::command]
pub async fn archive_get_album_photos(
    state: State<'_, AppState>,
    owner_id: i64,
    album_id: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<AlbumPhotoDto>, SerializedError> {
    let db = db_snapshot(&state)?;
    db.get_album_photos(owner_id, album_id, limit, offset)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn archive_find_duplicates(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<DuplicatesReportDto, SerializedError> {
    let db = db_snapshot(&state)?;
    db.find_sha256_duplicates(limit.unwrap_or(200))
        .map_err(Into::into)
}

#[tauri::command]
pub async fn sync_start(
    app: AppHandle,
    state: State<'_, AppState>,
    req: StartSyncRequest,
) -> Result<(), SerializedError> {
    let db = db_snapshot(&state)?;
    let settings = settings_snapshot(&state)?;
    state
        .sync
        .start(app, state.auth.clone(), state.vk.clone(), db, settings, req)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn sync_pause(state: State<'_, AppState>) -> Result<(), SerializedError> {
    state.sync.pause().await.map_err(Into::into)
}

#[tauri::command]
pub async fn sync_resume(state: State<'_, AppState>) -> Result<(), SerializedError> {
    state.sync.resume().await.map_err(Into::into)
}

#[tauri::command]
pub async fn sync_stop(state: State<'_, AppState>) -> Result<(), SerializedError> {
    state.sync.stop().await;
    Ok(())
}

#[tauri::command]
pub async fn sync_get_status(
    state: State<'_, AppState>,
) -> Result<SyncProgressEvent, SerializedError> {
    Ok(state.sync.status().await)
}

#[tauri::command]
pub async fn sync_submit_captcha(
    state: State<'_, AppState>,
    sid: String,
    key: Option<String>,
) -> Result<(), SerializedError> {
    state.sync.submit_captcha(sid, key).await.map_err(Into::into)
}

#[tauri::command]
pub async fn archive_list_peers(
    state: State<'_, AppState>,
) -> Result<Vec<PeerRecord>, SerializedError> {
    let db = db_snapshot(&state)?;
    db.list_peers().map_err(Into::into)
}

#[tauri::command]
pub async fn archive_get_messages(
    state: State<'_, AppState>,
    peer_id: i64,
    limit: i64,
    offset: i64,
    att_type_filter: Option<String>,
) -> Result<Vec<MessageDto>, SerializedError> {
    let db = db_snapshot(&state)?;
    db.get_messages(peer_id, limit, offset, att_type_filter.as_deref())
        .map_err(Into::into)
}

#[tauri::command]
pub async fn archive_search_fts(
    state: State<'_, AppState>,
    query: SearchQuery,
) -> Result<Vec<SearchHitDto>, SerializedError> {
    let db = db_snapshot(&state)?;
    db.search_fts(&query).map_err(Into::into)
}

#[tauri::command]
pub async fn archive_list_voice_messages(
    state: State<'_, AppState>,
    filter: VoiceFilter,
) -> Result<Vec<VoiceMessageItemDto>, SerializedError> {
    let db = db_snapshot(&state)?;
    db.list_voice_messages(&filter).map_err(Into::into)
}

#[tauri::command]
pub async fn archive_export_transcripts(
    state: State<'_, AppState>,
    peer_id: Option<i64>,
    format: String,
) -> Result<ExportResult, SerializedError> {
    let db = db_snapshot(&state)?;
    let settings = settings_snapshot(&state)?;
    let ext = match format.as_str() {
        "json" => "json",
        "md" => "md",
        _ => "txt",
    };
    let scope = peer_id
        .map(|id| format!("peer_{id}"))
        .unwrap_or_else(|| "all".into());
    let dest = settings
        .archive_root
        .join("exports")
        .join(format!("voice_transcripts_{scope}.{ext}"));
    db.export_voice_transcripts(peer_id, &format, &dest)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn archive_get_analytics(
    state: State<'_, AppState>,
    peer_id: Option<i64>,
) -> Result<DialogAnalyticsDto, SerializedError> {
    let db = db_snapshot(&state)?;
    db.get_analytics(peer_id).map_err(Into::into)
}

#[tauri::command]
pub async fn archive_export_dialog(
    state: State<'_, AppState>,
    peer_id: i64,
    format: String,
) -> Result<ExportResult, SerializedError> {
    let db = db_snapshot(&state)?;
    let settings = settings_snapshot(&state)?;
    let ext = if format == "html" { "html" } else { "json" };
    let dest = settings
        .archive_root
        .join("exports")
        .join(format!("dialog_{peer_id}.{ext}"));
    db.export_dialog(peer_id, &format, &dest).map_err(Into::into)
}

#[tauri::command]
pub async fn import_vk_zip(
    app: AppHandle,
    state: State<'_, AppState>,
    zip_path: String,
) -> Result<ImportSummary, SerializedError> {
    let db = db_snapshot(&state)?;
    let path = PathBuf::from(zip_path);
    tokio::task::spawn_blocking(move || import_vk_archive_zip(&path, &db, Some(&app)))
        .await
        .map_err(|e| AppError::Other(e.to_string()))?
        .map_err(Into::into)
}

pub(crate) fn is_allowed_external_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    matches!(
        trimmed,
        "https://vkhost.github.io/"
            | "https://vkhost.github.io"
            | "https://github.com/ItsLouan/VK-Archive"
            | "https://github.com/ItsLouan/VK-Archive/releases"
            | "https://github.com/ItsLouan/VK-Archive/releases/latest"
            | "https://github.com/ItsLouan/VK-Archive/blob/main/LICENSE"
            | "https://github.com/ItsLouan/VK-Dialog-Photo-Archiver"
            | "https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases"
            | "https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/releases/latest"
            | "https://github.com/ItsLouan/VK-Dialog-Photo-Archiver/blob/main/LICENSE"
            | "https://pay.cloudtips.ru/p/191a048d"
    )
}

#[tauri::command]
pub async fn open_external_url(app: AppHandle, url: String) -> Result<(), SerializedError> {
    let trimmed = url.trim();
    if !is_allowed_external_url(trimmed) {
        return Err(AppError::UnsafeUrl("Запрещено открывать этот внешний URL".into()).into());
    }
    app.opener()
        .open_url(trimmed, None::<&str>)
        .map_err(|e| AppError::Other(format!("Не удалось открыть браузер: {e}")).into())
}

#[tauri::command]
pub async fn auth_start_browser_bridge(
    app: AppHandle,
    state: State<'_, AppState>,
    remember: bool,
) -> Result<AuthBridgeSessionDto, SerializedError> {
    state
        .bridge
        .start_session(app, state.auth.clone(), state.vk.clone(), remember)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn auth_stop_browser_bridge(state: State<'_, AppState>) -> Result<(), SerializedError> {
    state.bridge.stop().await;
    Ok(())
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<UpdateInfoDto, SerializedError> {
    let current = app.package_info().version.to_string();
    check_for_updates(&current).await.map_err(Into::into)
}

#[tauri::command]
pub async fn update_download_and_verify(
    asset_url: String,
    asset_name: String,
    sha256sums_url: Option<String>,
) -> Result<DownloadedUpdateDto, SerializedError> {
    download_and_verify_update(&asset_url, &asset_name, sha256sums_url.as_deref())
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_launch_installer(
    app: AppHandle,
    file_path: String,
) -> Result<(), SerializedError> {
    let canon = validate_downloaded_update_path(&file_path)?;
    let kind = detect_install_kind();
    let lower_name = canon
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let launch_directly = matches!(kind, "setup" | "dmg" | "deb")
        && (lower_name.ends_with("-setup.exe")
            || lower_name.ends_with(".dmg")
            || lower_name.ends_with(".deb"));

    if launch_directly {
        app.opener()
            .open_path(canon.to_string_lossy().as_ref(), None::<&str>)
            .map_err(|e| AppError::Other(format!("Не удалось запустить установщик: {e}")).into())
    } else {
        let parent = canon
            .parent()
            .ok_or_else(|| AppError::Other("Не удалось определить папку обновления".into()))?;
        app.opener()
            .open_path(parent.to_string_lossy().as_ref(), None::<&str>)
            .map_err(|e| AppError::Other(format!("Не удалось открыть папку обновления: {e}")).into())
    }
}

#[cfg(test)]
mod tests {
    use super::is_allowed_external_url;

    #[test]
    fn allows_only_whitelisted_https_urls() {
        assert!(is_allowed_external_url("https://vkhost.github.io/"));
        assert!(is_allowed_external_url("https://vkhost.github.io"));
        assert!(is_allowed_external_url("https://github.com/ItsLouan/VK-Archive"));
        assert!(is_allowed_external_url("https://pay.cloudtips.ru/p/191a048d"));
        assert!(!is_allowed_external_url("http://vkhost.github.io/"));
        assert!(!is_allowed_external_url("file:///C:/Windows/cmd.exe"));
        assert!(!is_allowed_external_url("https://evil.example/"));
    }
}
