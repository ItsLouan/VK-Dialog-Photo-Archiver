import React, { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen, KeyRound, LogOut, ShieldCheck } from "lucide-react";
import { api } from "../api/tauri";
import type { AppSettings, AuthStatusDto } from "../types/archive";
import { formatError } from "../utils/format";

interface SettingsViewProps {
  auth: AuthStatusDto | null;
  settings: AppSettings;
  onAuthChange: (a: AuthStatusDto) => void;
  onSettingsChange: (s: AppSettings) => void;
}

export const SettingsView: React.FC<SettingsViewProps> = ({
  auth,
  settings,
  onAuthChange,
  onSettingsChange,
}) => {
  const [tokenInput, setTokenInput] = useState("");
  const [rememberToken, setRememberToken] = useState(settings.rememberToken);
  const [pkceClientId, setPkceClientId] = useState("");
  const [pkceScope, setPkceScope] = useState("photos,docs,video,audio");
  const [busy, setBusy] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  React.useEffect(() => {
    setRememberToken(settings.rememberToken);
  }, [settings.rememberToken]);

  const handleTokenLogin = async () => {
    setBusy(true);
    setStatusMsg(null);
    try {
      const next = await api.authLoginToken(tokenInput, rememberToken);
      onAuthChange(next);
      onSettingsChange({ ...settings, rememberToken });
      setTokenInput("");
      setStatusMsg("Вход выполнен успешно.");
    } catch (e) {
      setStatusMsg(formatError(e));
    } finally {
      setBusy(false);
    }
  };

  const handlePkceLogin = async () => {
    setBusy(true);
    setStatusMsg(null);
    try {
      const next = await api.authStartPkce(pkceClientId, pkceScope, rememberToken);
      onAuthChange(next);
      onSettingsChange({ ...settings, rememberToken });
      setStatusMsg("Авторизация VK ID завершена.");
    } catch (e) {
      setStatusMsg(formatError(e));
    } finally {
      setBusy(false);
    }
  };

  const handleLogout = async () => {
    setBusy(true);
    try {
      const next = await api.authLogout();
      onAuthChange(next);
      setRememberToken(false);
      onSettingsChange({ ...settings, rememberToken: false });
      setStatusMsg("Сессия завершена, токен удалён из хранилища учётных данных ОС.");
    } catch (e) {
      setStatusMsg(formatError(e));
    } finally {
      setBusy(false);
    }
  };

  const handlePickArchiveRoot = async () => {
    const dir = await openDialog({ directory: true, multiple: false });
    if (dir && typeof dir === "string") {
      try {
        const updated = await api.settingsUpdate({ ...settings, archiveRoot: dir });
        onSettingsChange(updated);
        setStatusMsg("Каталог архива обновлён.");
      } catch (e) {
        setStatusMsg(formatError(e));
      }
    }
  };

  const handleUpdateLimits = async (patch: Partial<AppSettings>) => {
    try {
      const updated = await api.settingsUpdate({ ...settings, ...patch });
      onSettingsChange(updated);
    } catch (e) {
      setStatusMsg(formatError(e));
    }
  };

  return (
    <div className="flex-1 overflow-y-auto p-6 max-w-3xl space-y-5">
      <div>
        <h1 className="text-lg font-semibold m-0">Настройки и безопасность</h1>
        <p className="text-xs text-[var(--text-secondary)] m-0 mt-1">
          Токены никогда не сохраняются в открытые файлы и хранятся только в Диспетчере учётных
          данных Windows
        </p>
      </div>

      {statusMsg && <div className="mono-card px-3.5 py-2.5 text-xs">{statusMsg}</div>}

      {/* Auth Section */}
      <div className="mono-card p-5 space-y-4">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider">
            <ShieldCheck className="w-4 h-4" />
            <span>Авторизация ВКонтакте</span>
          </div>
          {auth?.authenticated && (
            <button
              type="button"
              onClick={handleLogout}
              disabled={busy}
              className="mono-btn-secondary px-2.5 py-1 text-xs flex items-center gap-1.5"
            >
              <LogOut className="w-3.5 h-3.5" />
              <span>Выйти и забыть токен</span>
            </button>
          )}
        </div>

        {auth?.authenticated && (
          <div className="mono-elevated p-3 flex items-center justify-between text-xs">
            <div>
              <div className="font-medium">{auth.fullName || `id${auth.userId}`}</div>
              <div className="font-mono-num text-[11px] text-[var(--text-muted)]">
                Отпечаток: {auth.tokenFingerprint} · Keyring:{" "}
                {auth.persistedInKeychain ? "да" : "только в RAM"}
              </div>
            </div>
          </div>
        )}

        <div className="space-y-2.5">
          <label className="block text-xs font-medium">
            Вход по вашему access_token или ссылке редиректа (BYO-токен)
          </label>
          <div className="flex items-center gap-2">
            <input
              type="password"
              value={tokenInput}
              onChange={(e) => setTokenInput(e.target.value)}
              placeholder="Вставьте токен или URL после OAuth"
              autoComplete="off"
              className="mono-input flex-1 px-3 py-1.5 text-xs font-mono-num"
            />
            <button
              type="button"
              onClick={handleTokenLogin}
              disabled={busy || !tokenInput.trim()}
              className="mono-btn-primary px-3.5 py-1.5 text-xs flex items-center gap-1.5"
            >
              <KeyRound className="w-3.5 h-3.5" />
              <span>Проверить и войти</span>
            </button>
          </div>
          <label className="flex items-center gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
            <input
              type="checkbox"
              checked={rememberToken}
              onChange={(e) => setRememberToken(e.target.checked)}
            />
            <span>Сохранять токен в защищённом системном хранилище (Windows Credential Manager)</span>
          </label>
        </div>

        <div className="border-t border-[var(--border)] pt-4 space-y-2.5">
          <div className="text-xs font-medium">Официальный вход VK ID OAuth 2.1 + PKCE (Loopback)</div>
          <p className="text-[11px] text-[var(--text-muted)] m-0">
            Используется собственный App ID из кабинета VK ID. Примечание: доступ к API{" "}
            <code className="font-mono-num">messages</code> ограничен политикой VK для сторонних
            приложений — для полной истории без ограничений используйте также «Импорт ZIP».
          </p>
          <div className="grid grid-cols-12 gap-2">
            <input
              type="text"
              value={pkceClientId}
              onChange={(e) => setPkceClientId(e.target.value)}
              placeholder="VK ID App ID (цифры)"
              className="mono-input col-span-4 px-2.5 py-1.5 text-xs font-mono-num"
            />
            <input
              type="text"
              value={pkceScope}
              onChange={(e) => setPkceScope(e.target.value)}
              placeholder="scope"
              className="mono-input col-span-5 px-2.5 py-1.5 text-xs font-mono-num"
            />
            <button
              type="button"
              onClick={handlePkceLogin}
              disabled={busy || !pkceClientId.trim()}
              className="mono-btn-secondary col-span-3 px-3 py-1.5 text-xs"
            >
              Войти через VK ID
            </button>
          </div>
        </div>
      </div>

      {/* Archive Storage */}
      <div className="mono-card p-5 space-y-3">
        <div className="text-xs font-semibold uppercase tracking-wider">Расположение архива</div>
        <div className="flex items-center gap-2">
          <input
            type="text"
            readOnly
            value={settings.archiveRoot}
            className="mono-input flex-1 px-3 py-1.5 text-xs font-mono-num text-[var(--text-secondary)]"
          />
          <button
            type="button"
            onClick={handlePickArchiveRoot}
            className="mono-btn-secondary px-3 py-1.5 text-xs"
          >
            Изменить папку
          </button>
          <button
            type="button"
            onClick={() => api.archiveOpenFolder()}
            className="mono-btn-secondary px-3 py-1.5 text-xs flex items-center gap-1.5"
          >
            <FolderOpen className="w-3.5 h-3.5" />
            <span>Открыть</span>
          </button>
        </div>
      </div>

      {/* Engine Limits & Theme */}
      <div className="mono-card p-5 space-y-4">
        <div className="text-xs font-semibold uppercase tracking-wider">Производительность и вид</div>
        <div className="grid grid-cols-3 gap-4 text-xs">
          <div className="space-y-1">
            <label className="text-[var(--text-secondary)] block">Потоки загрузки (1–8)</label>
            <input
              type="number"
              min={1}
              max={8}
              value={settings.downloadWorkers}
              onChange={(e) =>
                handleUpdateLimits({ downloadWorkers: Number(e.target.value) || 4 })
              }
              className="mono-input w-full px-2.5 py-1.5 font-mono-num"
            />
          </div>
          <div className="space-y-1">
            <label className="text-[var(--text-secondary)] block">Макс. размер файла (МБ)</label>
            <input
              type="number"
              min={10}
              max={4096}
              value={settings.maxFileSizeMb}
              onChange={(e) =>
                handleUpdateLimits({ maxFileSizeMb: Number(e.target.value) || 500 })
              }
              className="mono-input w-full px-2.5 py-1.5 font-mono-num"
            />
          </div>
          <div className="space-y-1">
            <label className="text-[var(--text-secondary)] block">Монохромная тема</label>
            <select
              value={settings.theme}
              onChange={(e) =>
                handleUpdateLimits({ theme: e.target.value === "light" ? "light" : "dark" })
              }
              className="mono-input w-full px-2.5 py-1.5"
            >
              <option value="dark">Obsidian Dark</option>
              <option value="light">Paper Light</option>
            </select>
          </div>
        </div>
      </div>
    </div>
  );
};
