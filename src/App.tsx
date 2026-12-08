import React, { useEffect, useState } from "react";
import { api } from "./api/tauri";
import { CaptchaModal } from "./components/CaptchaModal";
import { Layout } from "./components/Layout";
import type {
  AppSettings,
  AppView,
  AuthStatusDto,
  CaptchaPromptEvent,
  SyncLogEvent,
  SyncProgressEvent,
  UpdateInfoDto,
} from "./types/archive";
import { applyThemeClass } from "./utils/themes";
import { AlbumsView } from "./views/AlbumsView";
import { AnalyticsView } from "./views/AnalyticsView";
import { ExplorerView } from "./views/ExplorerView";
import { ImportView } from "./views/ImportView";
import { SettingsView } from "./views/SettingsView";
import { SyncView } from "./views/SyncView";
import { VoiceHubView } from "./views/VoiceHubView";

const DEFAULT_SETTINGS: AppSettings = {
  archiveRoot: "",
  downloadWorkers: 4,
  maxFileSizeMb: 500,
  theme: "dark",
  rememberToken: false,
  enabledMediaTypes: [
    "photo",
    "audio_message",
    "doc",
    "video",
    "audio",
    "graffiti",
    "sticker",
  ],
  convertHeicToJpg: true,
  keepOriginalHeic: true,
  autoCheckUpdates: true,
};

const INITIAL_PROGRESS: SyncProgressEvent = {
  mode: "dialogs",
  state: "idle",
  currentPeerId: null,
  currentPeerTitle: null,
  peerIndex: 0,
  peerTotal: 0,
  messagesSynced: 0,
  filesQueued: 0,
  filesDownloaded: 0,
  filesSkipped: 0,
  filesFailed: 0,
  bytesDownloaded: 0,
  etaSeconds: null,
};

export const App: React.FC = () => {
  const [view, setView] = useState<AppView>("sync");
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [auth, setAuth] = useState<AuthStatusDto | null>(null);
  const [progress, setProgress] = useState<SyncProgressEvent>(INITIAL_PROGRESS);
  const [logs, setLogs] = useState<SyncLogEvent[]>([]);
  const [captcha, setCaptcha] = useState<CaptchaPromptEvent | null>(null);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfoDto | null>(null);

  useEffect(() => {
    if (["stopped", "completed", "error", "idle"].includes(progress.state)) {
      setCaptcha(null);
    }
  }, [progress.state]);

  useEffect(() => {
    applyThemeClass(DEFAULT_SETTINGS.theme);
    api
      .settingsGet()
      .then((s) => {
        setSettings(s);
        applyThemeClass(s.theme);
        if (s.autoCheckUpdates) {
          api.updateCheck().then(setUpdateInfo).catch(() => {});
        }
      })
      .catch(() => {});

    api
      .authRestoreFromKeychain()
      .then(setAuth)
      .catch(() => {
        api.authGetStatus().then(setAuth).catch(() => {});
      });

    api.syncGetStatus().then(setProgress).catch(() => {});

    let disposed = false;
    let unlistenProgress: (() => void) | null = null;
    let unlistenLog: (() => void) | null = null;
    let unlistenCaptcha: (() => void) | null = null;
    let unlistenBridge: (() => void) | null = null;

    api.onSyncProgress(setProgress).then((fn) => {
      if (disposed) fn();
      else unlistenProgress = fn;
    });
    api
      .onSyncLog((ev) => {
        setLogs((prev) => [...prev.slice(-999), ev]);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenLog = fn;
      });
    api.onSyncCaptcha(setCaptcha).then((fn) => {
      if (disposed) fn();
      else unlistenCaptcha = fn;
    });
    api.onAuthBridgeCompleted(setAuth).then((fn) => {
      if (disposed) fn();
      else unlistenBridge = fn;
    });

    return () => {
      disposed = true;
      unlistenProgress?.();
      unlistenLog?.();
      unlistenCaptcha?.();
      unlistenBridge?.();
    };
  }, []);

  const handleSettingsChange = (next: AppSettings) => {
    setSettings(next);
    applyThemeClass(next.theme);
  };

  return (
    <Layout
      activeView={view}
      onNavigate={setView}
      auth={auth}
      syncState={progress.state}
      syncMode={progress.mode}
      updateInfo={updateInfo}
    >
      {view === "sync" && (
        <SyncView
          auth={auth}
          settings={settings}
          progress={progress}
          logs={logs}
          onGoSettings={() => setView("settings")}
        />
      )}
      {view === "albums" && (
        <AlbumsView
          auth={auth}
          progress={progress}
          logs={logs}
          onGoSettings={() => setView("settings")}
        />
      )}
      {view === "explorer" && <ExplorerView />}
      {view === "voice" && <VoiceHubView />}
      {view === "analytics" && <AnalyticsView />}
      {view === "import" && <ImportView />}
      {view === "settings" && (
        <SettingsView
          auth={auth}
          settings={settings}
          onAuthChange={setAuth}
          onSettingsChange={handleSettingsChange}
          updateInfo={updateInfo}
          onUpdateInfoChange={setUpdateInfo}
        />
      )}
      {captcha && (
        <CaptchaModal
          captcha={captcha}
          onSubmit={(sid, key) => {
            setCaptcha(null);
            api.syncSubmitCaptcha(sid, key).catch(() => {});
          }}
        />
      )}
    </Layout>
  );
};

export default App;
