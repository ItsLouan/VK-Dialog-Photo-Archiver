pub mod auth;
pub mod commands;
pub mod db;
pub mod error;
pub mod importer;
pub mod protocol;
pub mod settings;
pub mod sync;
pub mod updater;
pub mod vk;

use crate::auth::bridge::AuthBridgeManager;
use crate::auth::AuthManager;
use crate::commands::AppState;
use crate::db::Database;
use crate::protocol::handle_archive_protocol;
use crate::settings::load_settings;
use crate::sync::engine::SyncEngine;
use crate::vk::client::VkApiClient;
use std::sync::{Arc, RwLock};
use tauri::{Manager, WindowEvent};

pub fn run() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .without_time()
        .init();

    let initial_settings = load_settings();
    let db = Database::open(&initial_settings.db_path())
        .expect("Failed to open archive SQLite database");
    let settings_arc = Arc::new(RwLock::new(initial_settings));
    let db_arc = Arc::new(RwLock::new(db));
    let vk_client = VkApiClient::new().expect("Failed to create VK HTTP client");
    let sync_engine = SyncEngine::new();
    let auth_mgr = AuthManager::new();
    let auth_bridge = AuthBridgeManager::new();

    let proto_settings = settings_arc.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("archive", move |_ctx, request, responder| {
            let s = proto_settings.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let resp = handle_archive_protocol(&s, request);
                responder.respond(resp);
            });
        })
        .manage(AppState {
            settings: settings_arc,
            db: db_arc,
            auth: auth_mgr,
            bridge: auth_bridge,
            vk: vk_client,
            sync: sync_engine,
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { .. } = event {
                let state = window.state::<AppState>();
                let sync = state.sync.clone();
                let bridge = state.bridge.clone();
                tauri::async_runtime::spawn(async move {
                    sync.stop().await;
                    bridge.stop().await;
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::auth_get_status,
            commands::auth_restore_from_keychain,
            commands::auth_login_token,
            commands::auth_check_permissions,
            commands::auth_logout,
            commands::settings_get,
            commands::settings_update,
            commands::archive_open_folder,
            commands::vk_list_conversations,
            commands::vk_resolve_peer,
            commands::vk_list_photo_albums,
            commands::sync_start,
            commands::sync_albums_start,
            commands::sync_pause,
            commands::sync_resume,
            commands::sync_stop,
            commands::sync_get_status,
            commands::sync_submit_captcha,
            commands::archive_list_peers,
            commands::archive_list_albums,
            commands::archive_get_album_photos,
            commands::archive_find_duplicates,
            commands::archive_get_messages,
            commands::archive_search_fts,
            commands::archive_list_voice_messages,
            commands::archive_export_transcripts,
            commands::archive_get_analytics,
            commands::archive_export_dialog,
            commands::import_vk_zip,
            commands::open_external_url,
            commands::auth_start_browser_bridge,
            commands::auth_stop_browser_bridge,
            commands::update_check,
            commands::update_download_and_verify,
            commands::update_launch_installer,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
