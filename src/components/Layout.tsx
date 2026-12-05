import React from "react";
import {
  ArrowUpCircle,
  AudioLines,
  BarChart3,
  DownloadCloud,
  FileArchive,
  FolderSearch,
  Moon,
  Palette,
  Settings,
  Sun,
} from "lucide-react";
import type { AppView, AuthStatusDto, UpdateInfoDto } from "../types/archive";
import { api } from "../api/tauri";
import { getThemePreset, type ThemeId } from "../utils/themes";
import pkg from "../../package.json";

interface LayoutProps {
  activeView: AppView;
  onNavigate: (v: AppView) => void;
  theme: ThemeId;
  onToggleTheme: () => void;
  auth: AuthStatusDto | null;
  syncState: string;
  updateInfo?: UpdateInfoDto | null;
  children: React.ReactNode;
}

const NAV_ITEMS: { id: AppView; label: string; icon: React.ComponentType<{ className?: string }> }[] = [
  { id: "sync", label: "Архивация", icon: DownloadCloud },
  { id: "explorer", label: "Поиск и чаты", icon: FolderSearch },
  { id: "voice", label: "Голосовые", icon: AudioLines },
  { id: "analytics", label: "Анализатор", icon: BarChart3 },
  { id: "import", label: "Импорт ZIP", icon: FileArchive },
  { id: "settings", label: "Настройки", icon: Settings },
];

export const Layout: React.FC<LayoutProps> = ({
  activeView,
  onNavigate,
  theme,
  onToggleTheme,
  auth,
  syncState,
  updateInfo,
  children,
}) => {
  const themePreset = getThemePreset(theme);
  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[var(--bg)] text-[var(--text-primary)]">
      {/* Monochrome Sidebar Rail */}
      <aside className="w-60 shrink-0 border-r border-[var(--border)] bg-[var(--surface)] flex flex-col justify-between">
        <div>
          <div className="px-4 py-4 border-b border-[var(--border)]">
            <div className="flex items-center justify-between">
              <span className="text-sm font-semibold tracking-tight">VK Local Archiver</span>
              <span className="font-mono-num text-[10px] px-1.5 py-0.5 border border-[var(--border)] rounded text-[var(--text-secondary)]">
                v{pkg.version}
              </span>
            </div>
            <p className="text-[11px] text-[var(--text-muted)] mt-1 m-0">
              Локальный архив и аналитика
            </p>
          </div>

          <nav className="p-2.5 space-y-1">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const isActive = activeView === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => onNavigate(item.id)}
                  className={`w-full flex items-center justify-between px-3 py-2 rounded-[5px] text-xs font-medium transition-colors ${
                    isActive
                      ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                      : "text-[var(--text-secondary)] hover:bg-[var(--subtle-hover)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon className="w-4 h-4 shrink-0" />
                    <span>{item.label}</span>
                  </span>
                  {item.id === "sync" && (syncState === "running" || syncState === "paused") && (
                    <span
                      className={`w-1.5 h-1.5 rounded-full ${
                        isActive ? "bg-[var(--accent-fg)]" : "bg-[var(--accent)]"
                      }`}
                    />
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Footer: Auth Indicator + Theme Switch */}
        <div className="p-3 border-t border-[var(--border)] space-y-2.5">
          <button
            type="button"
            onClick={() => onNavigate("settings")}
            className="w-full mono-elevated px-2.5 py-2 text-left hover:border-[var(--border-strong)] transition-colors"
          >
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-medium truncate">
                {auth?.authenticated ? auth.fullName || `id${auth.userId}` : "Автономный режим"}
              </span>
              <span
                className={`w-2 h-2 rounded-full border ${
                  auth?.authenticated
                    ? "bg-[var(--accent)] border-[var(--accent)]"
                    : "bg-transparent border-[var(--text-muted)]"
                }`}
              />
            </div>
            <div className="font-mono-num text-[10px] text-[var(--text-muted)] mt-0.5 truncate">
              {auth?.authenticated
                ? auth.tokenFingerprint || "Сессия активна"
                : "Войти в настройках"}
            </div>
          </button>

          {updateInfo?.updateAvailable && (
            <button
              type="button"
              onClick={() => onNavigate("settings")}
              className="w-full mono-elevated px-2.5 py-1.5 text-[11px] flex items-center justify-between border border-[var(--accent)] text-[var(--text-primary)] hover:bg-[var(--subtle-hover)] transition-colors"
            >
              <span className="flex items-center gap-1.5">
                <ArrowUpCircle className="w-3.5 h-3.5" />
                <span>Доступно v{updateInfo.latestVersion}</span>
              </span>
              <span className="text-[10px] text-[var(--text-muted)]">Обновить</span>
            </button>
          )}

          <button
            type="button"
            onClick={onToggleTheme}
            className="w-full mono-btn-secondary px-3 py-1.5 text-xs flex items-center justify-between"
            title="Переключить тему оформления"
          >
            <span>Тема</span>
            <span className="flex items-center gap-1.5 text-[var(--text-secondary)]">
              {theme === "dark" ? (
                <Moon className="w-3.5 h-3.5" />
              ) : theme === "light" ? (
                <Sun className="w-3.5 h-3.5" />
              ) : (
                <Palette className="w-3.5 h-3.5" />
              )}
              <span>{themePreset.shortName}</span>
            </span>
          </button>

          <div className="flex items-center justify-between px-1 text-[10px] text-[var(--text-muted)]">
            <button
              type="button"
              onClick={() =>
                api
                  .openExternalUrl("https://github.com/ItsLouan/VK-Dialog-Photo-Archiver")
                  .catch(() => {})
              }
              className="hover:text-[var(--text-primary)] transition-colors cursor-pointer bg-transparent border-0 p-0 text-[10px] text-[var(--text-muted)]"
            >
              by ItsLouan
            </button>
            <span className="font-mono-num">MIT</span>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 min-w-0 h-full overflow-hidden flex flex-col">
        {children}
      </main>
    </div>
  );
};
