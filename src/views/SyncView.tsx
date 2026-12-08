import React, { useMemo, useState } from "react";
import {
  CheckSquare,
  Download,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Search,
  Square,
  CircleStop,
} from "lucide-react";
import { api } from "../api/tauri";
import type {
  AppSettings,
  AuthStatusDto,
  SyncLogEvent,
  SyncProgressEvent,
  VkConversationSummary,
} from "../types/archive";
import {
  formatBytes,
  formatError,
  formatEta,
  mediaTypeLabel,
  peerTypeLabel,
  syncStateLabel,
} from "../utils/format";

interface SyncViewProps {
  auth: AuthStatusDto | null;
  settings: AppSettings;
  progress: SyncProgressEvent;
  logs: SyncLogEvent[];
  onGoSettings: () => void;
  onSyncCompleted?: () => void;
}

const ALL_MEDIA_TYPES = [
  "photo",
  "audio_message",
  "doc",
  "video",
  "audio",
  "graffiti",
  "sticker",
];

export const SyncView: React.FC<SyncViewProps> = ({
  auth,
  settings,
  progress,
  logs,
  onGoSettings,
}) => {
  const [conversations, setConversations] = useState<VkConversationSummary[]>([]);
  const [totalConversations, setTotalConversations] = useState<number>(0);
  const [selectedPeers, setSelectedPeers] = useState<Set<number>>(new Set());
  const [mediaTypes, setMediaTypes] = useState<Set<string>>(
    () => new Set(settings.enabledMediaTypes)
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [manualPeerInput, setManualPeerInput] = useState("");
  const [fullRescan, setFullRescan] = useState(false);
  const [loadingList, setLoadingList] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [showLogs, setShowLogs] = useState(true);

  React.useEffect(() => {
    setMediaTypes(new Set(settings.enabledMediaTypes));
  }, [settings.enabledMediaTypes]);

  const isRunning = progress.state === "running" || progress.state === "paused" || progress.state === "stopping";

  const loadConversations = async (append = false) => {
    setLoadingList(true);
    setErrorMsg(null);
    try {
      const offset = append ? conversations.length : 0;
      const page = await api.vkListConversations(offset, 100);
      setTotalConversations(page.count);
      setConversations((prev) => {
        if (!append) return page.items;
        const existing = new Set(prev.map((c) => c.peerId));
        return [...prev, ...page.items.filter((c) => !existing.has(c.peerId))];
      });
    } catch (e) {
      setErrorMsg(formatError(e));
    } finally {
      setLoadingList(false);
    }
  };

  const handleAddManualPeer = async () => {
    const raw = manualPeerInput.trim();
    if (!/^-?\d+$/.test(raw)) {
      setErrorMsg("peer_id должен состоять только из цифр (может начинаться с «-» для групп)");
      return;
    }
    const parsed = Number(raw);
    if (!Number.isSafeInteger(parsed) || parsed === 0 || parsed === 2000000000) {
      setErrorMsg("Введите корректный числовой peer_id (ЛС > 0, группа < 0, беседа > 2000000000)");
      return;
    }
    setErrorMsg(null);
    try {
      const peer = await api.vkResolvePeer(parsed);
      setConversations((prev) => {
        if (prev.some((c) => c.peerId === peer.peerId)) return prev;
        return [
          {
            peerId: peer.peerId,
            peerType: peer.peerType,
            title: peer.title,
            photoUrl: peer.photoUrl,
            lastMessageId: null,
            lastMessageDate: null,
            lastMessagePreview: "Добавлен вручную",
          },
          ...prev,
        ];
      });
      setSelectedPeers((prev) => new Set(prev).add(peer.peerId));
      setManualPeerInput("");
    } catch (e) {
      setErrorMsg(formatError(e));
    }
  };

  const togglePeer = (peerId: number) => {
    setSelectedPeers((prev) => {
      const next = new Set(prev);
      if (next.has(peerId)) next.delete(peerId);
      else next.add(peerId);
      return next;
    });
  };

  const toggleMediaType = (t: string) => {
    setMediaTypes((prev) => {
      const next = new Set(prev);
      if (next.has(t)) next.delete(t);
      else next.add(t);
      return next;
    });
  };

  const filteredConversations = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return conversations;
    return conversations.filter(
      (c) =>
        c.title.toLowerCase().includes(q) ||
        String(c.peerId).includes(q) ||
        (c.lastMessagePreview ?? "").toLowerCase().includes(q)
    );
  }, [conversations, searchQuery]);

  const handleStart = async () => {
    setErrorMsg(null);
    try {
      await api.syncStart({
        peerIds: Array.from(selectedPeers),
        enabledMediaTypes: Array.from(mediaTypes),
        fullRescan,
      });
    } catch (e) {
      setErrorMsg(formatError(e));
    }
  };

  const totalHandled = progress.filesDownloaded + progress.filesFailed;
  const pct =
    progress.filesQueued > 0
      ? Math.min(100, Math.round((totalHandled / progress.filesQueued) * 100))
      : progress.state === "completed"
      ? 100
      : 0;

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden p-5 gap-4">
      <div className="flex items-center justify-between">
        <div>
          <h1 className="text-lg font-semibold m-0">Загрузка диалогов</h1>
          <p className="text-xs text-[var(--text-secondary)] m-0 mt-0.5">
            Сохранение переписок, вложений и голосовых сообщений на диск
          </p>
        </div>

        <div className="flex items-center gap-2">
          {!auth?.authenticated ? (
            <button type="button" onClick={onGoSettings} className="mono-btn-primary text-xs px-3 py-2">
              Подключить аккаунт VK
            </button>
          ) : (
            <button
              type="button"
              onClick={() => loadConversations(false)}
              disabled={loadingList || isRunning}
              className="mono-btn-secondary text-xs px-3 py-2 flex items-center gap-1.5"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loadingList ? "animate-spin" : ""}`} />
              <span>{conversations.length ? "Обновить диалоги" : "Загрузить список диалогов"}</span>
            </button>
          )}
        </div>
      </div>

      {errorMsg && (
        <div className="mono-card px-3.5 py-2.5 text-xs border-[var(--border-strong)] flex items-center justify-between">
          <span>{errorMsg}</span>
          <button
            type="button"
            onClick={() => setErrorMsg(null)}
            className="text-[var(--text-muted)] hover:text-[var(--text-primary)]"
          >
            ✕
          </button>
        </div>
      )}

      {/* Main Split Grid */}
      <div className="flex-1 min-h-0 grid grid-cols-12 gap-4">
        {/* Left: Dialog Picker */}
        <div className="col-span-7 mono-card flex flex-col min-h-0 overflow-hidden">
          <div className="p-3 border-b border-[var(--border)] space-y-2.5">
            <div className="flex items-center gap-2">
              <div className="relative flex-1">
                <Search className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-2.5" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="Поиск по названию или peer_id..."
                  className="mono-input w-full pl-8 pr-3 py-1.5 text-xs"
                />
              </div>
              <span className="font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">
                Выбрано: {selectedPeers.size}
              </span>
            </div>

            <div className="flex items-center gap-2">
              <input
                type="text"
                value={manualPeerInput}
                onChange={(e) => setManualPeerInput(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && handleAddManualPeer()}
                placeholder="ID пользователя, группы (-123) или беседы (2000000001)"
                className="mono-input flex-1 px-2.5 py-1.5 text-xs font-mono-num"
              />
              <button
                type="button"
                onClick={handleAddManualPeer}
                disabled={!auth?.authenticated || isRunning}
                className="mono-btn-secondary text-xs px-2.5 py-1.5 flex items-center gap-1"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>Добавить</span>
              </button>
            </div>
          </div>

          <div className="flex-1 overflow-y-auto divide-y divide-[var(--border)]">
            {filteredConversations.length === 0 ? (
              <div className="p-8 text-center text-xs text-[var(--text-muted)]">
                {auth?.authenticated
                  ? "Нажмите «Загрузить список диалогов» или добавьте peer_id вручную."
                  : "Войдите в VK в разделе «Настройки» или импортируйте готовый ZIP-архив во вкладке «Импорт ZIP»."}
              </div>
            ) : (
              filteredConversations.map((c) => {
                const checked = selectedPeers.has(c.peerId);
                return (
                  <button
                    key={c.peerId}
                    type="button"
                    disabled={isRunning}
                    onClick={() => togglePeer(c.peerId)}
                    className={`w-full px-3.5 py-2.5 text-left flex items-center gap-3 hover:bg-[var(--subtle-hover)] transition-colors ${
                      checked ? "bg-[var(--elevated)]" : ""
                    }`}
                  >
                    {checked ? (
                      <CheckSquare className="w-4 h-4 shrink-0 text-[var(--accent)]" />
                    ) : (
                      <Square className="w-4 h-4 shrink-0 text-[var(--text-muted)]" />
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-medium truncate">{c.title}</span>
                        <span className="font-mono-num text-[10px] text-[var(--text-muted)] shrink-0">
                          {peerTypeLabel(c.peerType)} · id {c.peerId}
                        </span>
                      </div>
                      {c.lastMessagePreview && (
                        <p className="text-[11px] text-[var(--text-muted)] truncate m-0 mt-0.5">
                          {c.lastMessagePreview}
                        </p>
                      )}
                    </div>
                  </button>
                );
              })
            )}
            {conversations.length > 0 && conversations.length < totalConversations && (
              <div className="p-3 text-center">
                <button
                  type="button"
                  disabled={loadingList || isRunning}
                  onClick={() => loadConversations(true)}
                  className="mono-btn-secondary text-xs px-3 py-1.5"
                >
                  Загрузить ещё ({conversations.length} из {totalConversations})
                </button>
              </div>
            )}
          </div>
        </div>

        {/* Right: Options & Live Controls */}
        <div className="col-span-5 flex flex-col gap-4 min-h-0">
          <div className="mono-card p-4 space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
                Типы вложений
              </span>
              <label className="flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)] cursor-pointer">
                <input
                  type="checkbox"
                  checked={fullRescan}
                  disabled={isRunning}
                  onChange={(e) => setFullRescan(e.target.checked)}
                />
                <span>Перекачать всю историю</span>
              </label>
            </div>

            <div className="flex flex-wrap gap-1.5">
              {ALL_MEDIA_TYPES.map((t) => {
                const active = mediaTypes.has(t);
                return (
                  <button
                    key={t}
                    type="button"
                    disabled={isRunning}
                    onClick={() => toggleMediaType(t)}
                    className={`px-2.5 py-1 text-xs rounded-[4px] border transition-colors ${
                      active
                        ? "bg-[var(--accent)] text-[var(--accent-fg)] border-[var(--accent)]"
                        : "bg-[var(--bg)] text-[var(--text-secondary)] border-[var(--border)] hover:border-[var(--border-strong)]"
                    }`}
                  >
                    {mediaTypeLabel(t)}
                  </button>
                );
              })}
            </div>

            <div className="pt-2 flex items-center gap-2">
              <button
                type="button"
                onClick={handleStart}
                disabled={isRunning || selectedPeers.size === 0 || !auth?.authenticated}
                className="mono-btn-primary flex-1 py-2 px-3 text-xs flex items-center justify-center gap-2"
              >
                <Download className="w-3.5 h-3.5" />
                <span>Начать загрузку</span>
              </button>

              {progress.state === "running" && (
                <button
                  type="button"
                  onClick={() => api.syncPause()}
                  className="mono-btn-secondary py-2 px-3 text-xs flex items-center gap-1.5"
                >
                  <Pause className="w-3.5 h-3.5" />
                  <span>Пауза</span>
                </button>
              )}

              {progress.state === "paused" && (
                <button
                  type="button"
                  onClick={() => api.syncResume()}
                  className="mono-btn-primary py-2 px-3 text-xs flex items-center gap-1.5"
                >
                  <Play className="w-3.5 h-3.5" />
                  <span>Продолжить</span>
                </button>
              )}

              {isRunning && (
                <button
                  type="button"
                  onClick={() => api.syncStop()}
                  className="mono-btn-secondary py-2 px-3 text-xs flex items-center gap-1.5"
                >
                  <CircleStop className="w-3.5 h-3.5" />
                  <span>Стоп</span>
                </button>
              )}
            </div>
          </div>

          {/* Progress Telemetry */}
          <div className="mono-card p-4 space-y-3">
            {progress.mode === "albums" ? (
              <div className="text-xs text-[var(--text-secondary)]">
                {isRunning
                  ? "Сейчас выполняется загрузка фотоальбомов (см. раздел «Альбомы»)."
                  : "Готово к загрузке диалогов."}
              </div>
            ) : (
              <>
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium truncate">
                    {progress.currentPeerTitle
                      ? `${progress.currentPeerTitle} (${progress.peerIndex}/${progress.peerTotal})`
                      : syncStateLabel(progress.state)}
                  </span>
                  <span className="font-mono-num text-[var(--text-secondary)]">
                    Осталось: {formatEta(progress.etaSeconds)}
                  </span>
                </div>

                <div className="w-full h-1.5 bg-[var(--bg)] border border-[var(--border)] rounded-full overflow-hidden">
                  <div
                    className="h-full bg-[var(--accent)] transition-all duration-200"
                    style={{ width: `${pct}%` }}
                  />
                </div>

                <div className="grid grid-cols-4 gap-2 text-center">
                  <div className="mono-elevated p-2">
                    <div className="font-mono-num text-sm font-semibold">{progress.messagesSynced}</div>
                    <div className="text-[10px] text-[var(--text-muted)]">Сообщений</div>
                  </div>
                  <div className="mono-elevated p-2">
                    <div className="font-mono-num text-sm font-semibold">{progress.filesDownloaded}</div>
                    <div className="text-[10px] text-[var(--text-muted)]">Скачано</div>
                  </div>
                  <div className="mono-elevated p-2">
                    <div className="font-mono-num text-sm font-semibold">{progress.filesFailed}</div>
                    <div className="text-[10px] text-[var(--text-muted)]">Ошибок</div>
                  </div>
                  <div className="mono-elevated p-2">
                    <div className="font-mono-num text-sm font-semibold">
                      {formatBytes(progress.bytesDownloaded)}
                    </div>
                    <div className="text-[10px] text-[var(--text-muted)]">Объём</div>
                  </div>
                </div>
              </>
            )}
          </div>

          {/* Live Sanitized Log */}
          <div className="mono-card flex-1 min-h-0 flex flex-col overflow-hidden">
            <div className="px-3 py-2 border-b border-[var(--border)] flex items-center justify-between">
              <span className="text-[11px] font-medium text-[var(--text-secondary)]">
                Лог{logs.length > 0 ? ` (${logs.length})` : ""}
              </span>
              <button
                type="button"
                onClick={() => setShowLogs((v) => !v)}
                className="text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              >
                {showLogs ? "Свернуть" : "Развернуть"}
              </button>
            </div>
            {showLogs && (
              <div className="flex-1 overflow-y-auto p-2.5 font-mono-num text-[11px] space-y-1 text-[var(--text-secondary)]">
                {logs.length === 0 ? (
                  <div className="text-[var(--text-muted)]">Пока пусто.</div>
                ) : (
                  logs.map((l, idx) => (
                    <div key={idx} className="leading-snug break-all">
                      <span className="text-[var(--text-muted)]">[{l.level.toUpperCase()}]</span>{" "}
                      <span>{l.message}</span>
                    </div>
                  ))
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
