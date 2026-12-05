import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  AuthBridgeSessionDto,
  AuthStatusDto,
  CaptchaPromptEvent,
  ConversationsPage,
  DialogAnalyticsDto,
  DownloadedUpdateDto,
  ExportResult,
  ImportProgressEvent,
  ImportSummary,
  MessageDto,
  PeerRecord,
  SearchHitDto,
  SyncLogEvent,
  SyncProgressEvent,
  UpdateInfoDto,
  VoiceMessageItemDto,
} from "../types/archive";

const hasTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const api = {
  authGetStatus: () => invoke<AuthStatusDto>("auth_get_status"),
  authRestoreFromKeychain: () => invoke<AuthStatusDto>("auth_restore_from_keychain"),
  authLoginToken: (rawInput: string, remember: boolean) =>
    invoke<AuthStatusDto>("auth_login_token", { rawInput, remember }),
  authCheckPermissions: () => invoke<AuthStatusDto>("auth_check_permissions"),
  authStartPkce: (clientId: string, scope: string, remember: boolean) =>
    invoke<AuthStatusDto>("auth_start_pkce", { clientId, scope, remember }),
  authLogout: () => invoke<AuthStatusDto>("auth_logout"),

  settingsGet: () => invoke<AppSettings>("settings_get"),
  settingsUpdate: (newSettings: AppSettings) =>
    invoke<AppSettings>("settings_update", { newSettings }),
  archiveOpenFolder: (subpath?: string) =>
    invoke<void>("archive_open_folder", { subpath: subpath ?? null }),

  vkListConversations: (offset: number, count: number) =>
    invoke<ConversationsPage>("vk_list_conversations", { offset, count }),
  vkResolvePeer: (peerId: number) =>
    invoke<PeerRecord>("vk_resolve_peer", { peerId }),

  syncStart: (req: {
    peerIds: number[];
    enabledMediaTypes: string[];
    fullRescan: boolean;
  }) => invoke<void>("sync_start", { req }),
  syncPause: () => invoke<void>("sync_pause"),
  syncResume: () => invoke<void>("sync_resume"),
  syncStop: () => invoke<void>("sync_stop"),
  syncGetStatus: () => invoke<SyncProgressEvent>("sync_get_status"),
  syncSubmitCaptcha: (sid: string, key: string | null) =>
    invoke<void>("sync_submit_captcha", { sid, key }),

  archiveListPeers: () => invoke<PeerRecord[]>("archive_list_peers"),
  archiveGetMessages: (
    peerId: number,
    limit: number,
    offset: number,
    attTypeFilter?: string | null
  ) =>
    invoke<MessageDto[]>("archive_get_messages", {
      peerId,
      limit,
      offset,
      attTypeFilter: attTypeFilter ?? null,
    }),
  archiveSearchFts: (query: {
    query: string;
    peerId?: number | null;
    sourceKind?: string | null;
    attType?: string | null;
    limit?: number;
    offset?: number;
  }) => invoke<SearchHitDto[]>("archive_search_fts", { query }),

  archiveListVoiceMessages: (filter: {
    peerId?: number | null;
    transcriptFilter?: string | null;
    query?: string | null;
    limit?: number;
    offset?: number;
  }) => invoke<VoiceMessageItemDto[]>("archive_list_voice_messages", { filter }),

  archiveExportTranscripts: (
    peerId: number | null,
    format: "txt" | "md" | "json"
  ) =>
    invoke<ExportResult>("archive_export_transcripts", {
      peerId,
      format,
    }),

  archiveGetAnalytics: (peerId?: number | null) =>
    invoke<DialogAnalyticsDto>("archive_get_analytics", { peerId: peerId ?? null }),

  archiveExportDialog: (
    peerId: number,
    format: "json" | "html"
  ) =>
    invoke<ExportResult>("archive_export_dialog", {
      peerId,
      format,
    }),

  importVkZip: (zipPath: string) =>
    invoke<ImportSummary>("import_vk_zip", { zipPath }),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  authStartBrowserBridge: (remember: boolean) =>
    invoke<AuthBridgeSessionDto>("auth_start_browser_bridge", { remember }),
  authStopBrowserBridge: () => invoke<void>("auth_stop_browser_bridge"),
  updateCheck: () => invoke<UpdateInfoDto>("update_check"),
  updateDownloadAndVerify: (
    assetUrl: string,
    assetName: string,
    sha256sumsUrl?: string | null
  ) =>
    invoke<DownloadedUpdateDto>("update_download_and_verify", {
      assetUrl,
      assetName,
      sha256sumsUrl: sha256sumsUrl ?? null,
    }),
  updateLaunchInstaller: (filePath: string) =>
    invoke<void>("update_launch_installer", { filePath }),

  onSyncProgress: (cb: (ev: SyncProgressEvent) => void): Promise<UnlistenFn> =>
    hasTauriRuntime()
      ? listen<SyncProgressEvent>("sync:progress", (e) => cb(e.payload))
      : Promise.resolve(() => {}),
  onSyncLog: (cb: (ev: SyncLogEvent) => void): Promise<UnlistenFn> =>
    hasTauriRuntime()
      ? listen<SyncLogEvent>("sync:log", (e) => cb(e.payload))
      : Promise.resolve(() => {}),
  onSyncCaptcha: (cb: (ev: CaptchaPromptEvent) => void): Promise<UnlistenFn> =>
    hasTauriRuntime()
      ? listen<CaptchaPromptEvent>("sync:captcha", (e) => cb(e.payload))
      : Promise.resolve(() => {}),
  onImportProgress: (cb: (ev: ImportProgressEvent) => void): Promise<UnlistenFn> =>
    hasTauriRuntime()
      ? listen<ImportProgressEvent>("import:progress", (e) => cb(e.payload))
      : Promise.resolve(() => {}),
  onAuthBridgeCompleted: (cb: (ev: AuthStatusDto) => void): Promise<UnlistenFn> =>
    hasTauriRuntime()
      ? listen<AuthStatusDto>("auth:bridge-completed", (e) => cb(e.payload))
      : Promise.resolve(() => {}),
};
