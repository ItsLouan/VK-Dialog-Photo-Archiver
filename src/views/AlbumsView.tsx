import React, { useEffect, useMemo, useState } from "react";
import {
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  CircleStop,
  CopyCheck,
  Download,
  FolderOpen,
  Image as ImageIcon,
  Layers,
  Pause,
  Play,
  RefreshCw,
  Search,
  Square,
  X,
} from "lucide-react";
import { api } from "../api/tauri";
import type {
  AlbumPhotoDto,
  ArchivedAlbumDto,
  AuthStatusDto,
  DuplicatesReportDto,
  SyncLogEvent,
  SyncProgressEvent,
  VkRemoteAlbumDto,
} from "../types/archive";
import {
  archiveMediaUrl,
  formatBytes,
  formatError,
  formatEta,
  formatTimestamp,
  syncStateLabel,
} from "../utils/format";

interface AlbumsViewProps {
  auth: AuthStatusDto | null;
  progress: SyncProgressEvent;
  logs: SyncLogEvent[];
  onGoSettings: () => void;
}

type AlbumsTab = "download" | "gallery" | "duplicates";

function albumKey(ownerId: number, albumId: number): string {
  return `${ownerId}:${albumId}`;
}

function parentSubpath(relPath: string): string {
  const clean = relPath.replace(/\\/g, "/");
  const idx = clean.lastIndexOf("/");
  return idx > 0 ? clean.slice(0, idx) : clean;
}

export const AlbumsView: React.FC<AlbumsViewProps> = ({
  auth,
  progress,
  logs,
  onGoSettings,
}) => {
  const [tab, setTab] = useState<AlbumsTab>("download");
  const [ownerInput, setOwnerInput] = useState("");
  const [ownerId, setOwnerId] = useState<number | null>(null);
  const [ownerName, setOwnerName] = useState<string>("");
  const [remoteAlbums, setRemoteAlbums] = useState<VkRemoteAlbumDto[]>([]);
  const [selectedIds, setSelectedIds] = useState<Set<number>>(new Set());
  const [loadingRemote, setLoadingRemote] = useState(false);
  const [fullRescan, setFullRescan] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Offline gallery state
  const PAGE_SIZE = 200;
  const [archivedAlbums, setArchivedAlbums] = useState<ArchivedAlbumDto[]>([]);
  const [activeAlbumKey, setActiveAlbumKey] = useState<string | null>(null);
  const [photos, setPhotos] = useState<AlbumPhotoDto[]>([]);
  const [hasMorePhotos, setHasMorePhotos] = useState(false);
  const [loadingPhotos, setLoadingPhotos] = useState(false);
  const [loadingMorePhotos, setLoadingMorePhotos] = useState(false);
  const [lightboxIdx, setLightboxIdx] = useState<number | null>(null);

  // Duplicates state
  const [duplicates, setDuplicates] = useState<DuplicatesReportDto | null>(null);
  const [loadingDuplicates, setLoadingDuplicates] = useState(false);

  const isRunning =
    progress.state === "running" ||
    progress.state === "paused" ||
    progress.state === "stopping";

  const loadArchivedAlbums = async () => {
    try {
      const list = await api.archiveListAlbums();
      setArchivedAlbums(list);
      if (list.length > 0 && !activeAlbumKey) {
        setActiveAlbumKey(albumKey(list[0].ownerId, list[0].albumId));
      }
    } catch {
      // non-Tauri test runtime or empty archive
    }
  };

  useEffect(() => {
    loadArchivedAlbums();
  }, []);

  useEffect(() => {
    if (
      progress.state === "completed" ||
      progress.state === "stopped" ||
      progress.state === "error"
    ) {
      loadArchivedAlbums();
    }
  }, [progress.state]);

  const activeArchivedAlbum = useMemo(
    () =>
      archivedAlbums.find((a) => albumKey(a.ownerId, a.albumId) === activeAlbumKey) ??
      null,
    [archivedAlbums, activeAlbumKey]
  );

  useEffect(() => {
    setLightboxIdx(null);
    setPhotos([]);
    if (tab !== "gallery" || !activeArchivedAlbum) return;
    let cancelled = false;
    setLoadingPhotos(true);
    setHasMorePhotos(false);
    api
      .archiveGetAlbumPhotos(
        activeArchivedAlbum.ownerId,
        activeArchivedAlbum.albumId,
        PAGE_SIZE,
        0
      )
      .then((items) => {
        if (!cancelled) {
          setPhotos(items);
          setHasMorePhotos(items.length === PAGE_SIZE);
        }
      })
      .catch((e) => {
        if (!cancelled) setErrorMsg(formatError(e));
      })
      .finally(() => {
        if (!cancelled) setLoadingPhotos(false);
      });
    return () => {
      cancelled = true;
    };
  }, [tab, activeArchivedAlbum]);

  const handleLoadMorePhotos = async () => {
    if (!activeArchivedAlbum || loadingMorePhotos || !hasMorePhotos) return;
    setLoadingMorePhotos(true);
    try {
      const more = await api.archiveGetAlbumPhotos(
        activeArchivedAlbum.ownerId,
        activeArchivedAlbum.albumId,
        PAGE_SIZE,
        photos.length
      );
      setPhotos((prev) => {
        const seen = new Set(prev.map((p) => p.id));
        return [...prev, ...more.filter((p) => !seen.has(p.id))];
      });
      setHasMorePhotos(more.length === PAGE_SIZE);
    } catch (e) {
      setErrorMsg(formatError(e));
    } finally {
      setLoadingMorePhotos(false);
    }
  };

  const loadDuplicates = async () => {
    setLoadingDuplicates(true);
    setErrorMsg(null);
    try {
      const rep = await api.archiveFindDuplicates(250);
      setDuplicates(rep);
    } catch (e) {
      setErrorMsg(formatError(e));
    } finally {
      setLoadingDuplicates(false);
    }
  };

  useEffect(() => {
    if (tab === "duplicates") {
      loadDuplicates();
    }
  }, [tab]);

  // Lightbox keyboard navigation
  useEffect(() => {
    if (lightboxIdx === null) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setLightboxIdx(null);
      if (ev.key === "ArrowLeft") {
        setLightboxIdx((prev) => (prev !== null && prev > 0 ? prev - 1 : prev));
      }
      if (ev.key === "ArrowRight") {
        setLightboxIdx((prev) =>
          prev !== null && prev + 1 < photos.length ? prev + 1 : prev
        );
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [lightboxIdx, photos.length]);

  const handleLoadRemoteAlbums = async () => {
    setLoadingRemote(true);
    setErrorMsg(null);
    try {
      const resp = await api.vkListPhotoAlbums(ownerInput.trim() || null);
      setOwnerId(resp.ownerId);
      setOwnerName(resp.ownerName);
      setRemoteAlbums(resp.items);
      setSelectedIds(new Set(resp.items.filter((a) => a.size > 0).map((a) => a.albumId)));
    } catch (e) {
      setErrorMsg(formatError(e));
    } finally {
      setLoadingRemote(false);
    }
  };

  const toggleAlbum = (albumId: number) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(albumId)) next.delete(albumId);
      else next.add(albumId);
      return next;
    });
  };

  const toggleAllAlbums = () => {
    if (selectedIds.size === remoteAlbums.length) {
      setSelectedIds(new Set());
    } else {
      setSelectedIds(new Set(remoteAlbums.map((a) => a.albumId)));
    }
  };

  const handleStartDownload = async () => {
    if (ownerId === null || selectedIds.size === 0) return;
    setErrorMsg(null);
    const chosen = remoteAlbums
      .filter((a) => selectedIds.has(a.albumId))
      .map((a) => ({
        albumId: a.albumId,
        title: a.title,
        description: a.description,
        size: a.size,
        coverUrl: a.coverUrl,
      }));
    try {
      await api.syncAlbumsStart({
        ownerId,
        ownerName,
        albums: chosen,
        fullRescan,
      });
    } catch (e) {
      setErrorMsg(formatError(e));
    }
  };

  const activePhoto = lightboxIdx !== null ? photos[lightboxIdx] ?? null : null;

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      {/* Header + Sub-navigation */}
      <div className="px-6 py-4 border-b border-[var(--border)] flex items-center justify-between gap-4 flex-wrap bg-[var(--surface)]">
        <div>
          <h1 className="text-lg font-semibold m-0">Фотоальбомы</h1>
          <p className="text-xs text-[var(--text-secondary)] m-0 mt-0.5">
            Сохранение альбомов профиля или сообщества, офлайн-галерея и поиск повторов
          </p>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setTab("download")}
            className={`px-3 py-1.5 rounded-[5px] text-xs font-medium transition-colors flex items-center gap-1.5 ${
              tab === "download"
                ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                : "mono-btn-secondary"
            }`}
          >
            <Download className="w-3.5 h-3.5" />
            <span>Скачать из ВК</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setTab("gallery");
              loadArchivedAlbums();
            }}
            className={`px-3 py-1.5 rounded-[5px] text-xs font-medium transition-colors flex items-center gap-1.5 ${
              tab === "gallery"
                ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                : "mono-btn-secondary"
            }`}
          >
            <ImageIcon className="w-3.5 h-3.5" />
            <span>Галерея ({archivedAlbums.length})</span>
          </button>
          <button
            type="button"
            onClick={() => setTab("duplicates")}
            className={`px-3 py-1.5 rounded-[5px] text-xs font-medium transition-colors flex items-center gap-1.5 ${
              tab === "duplicates"
                ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                : "mono-btn-secondary"
            }`}
          >
            <Layers className="w-3.5 h-3.5" />
            <span>Повторы файлов</span>
          </button>
        </div>
      </div>

      {errorMsg && (
        <div className="mx-6 mt-4 mono-card px-3.5 py-2.5 text-xs">{errorMsg}</div>
      )}

      {/* TAB 1: DOWNLOAD FROM VK */}
      {tab === "download" && (
        <div className="flex-1 overflow-y-auto p-6 space-y-5">
          {!auth?.authenticated && (
            <div className="mono-card p-4 flex items-center justify-between gap-3">
              <div className="text-xs text-[var(--text-secondary)]">
                Для загрузки фотоальбомов из ВКонтакте подключите аккаунт в настройках.
                Уже скачанные альбомы доступны во вкладке «Галерея».
              </div>
              <button
                type="button"
                onClick={onGoSettings}
                className="mono-btn-primary px-3 py-1.5 text-xs shrink-0"
              >
                Открыть настройки
              </button>
            </div>
          )}

          {/* Owner Lookup Bar */}
          <div className="mono-card p-4 space-y-3">
            <div className="flex items-center gap-2 flex-wrap">
              <div className="relative flex-1 min-w-[260px]">
                <Search className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-3 top-1/2 -translate-y-1/2" />
                <input
                  type="text"
                  value={ownerInput}
                  onChange={(e) => setOwnerInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && auth?.authenticated && !loadingRemote) {
                      handleLoadRemoteAlbums();
                    }
                  }}
                  placeholder="Ссылка на страницу или сообщество, @имя или ID (оставьте пустым для своих альбомов)"
                  className="mono-input w-full pl-8 pr-3 py-1.5 text-xs"
                />
              </div>
              <button
                type="button"
                onClick={handleLoadRemoteAlbums}
                disabled={!auth?.authenticated || loadingRemote}
                className="mono-btn-primary px-3.5 py-1.5 text-xs flex items-center gap-1.5 shrink-0"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${loadingRemote ? "animate-spin" : ""}`} />
                <span>{loadingRemote ? "Загрузка..." : "Показать альбомы"}</span>
              </button>
            </div>

            {remoteAlbums.length > 0 && (
              <div className="flex items-center justify-between gap-3 flex-wrap pt-2 border-t border-[var(--border)] text-xs">
                <div className="flex items-center gap-3 flex-wrap">
                  <span className="font-medium">
                    {ownerName}{" "}
                    <span className="text-[var(--text-muted)] font-mono-num">
                      (альбомов: {remoteAlbums.length})
                    </span>
                  </span>
                  <button
                    type="button"
                    onClick={toggleAllAlbums}
                    className="mono-btn-secondary px-2.5 py-1 text-[11px]"
                  >
                    {selectedIds.size === remoteAlbums.length
                      ? "Снять выделение"
                      : "Выбрать все"}
                  </button>
                  <label className="flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)] cursor-pointer">
                    <input
                      type="checkbox"
                      checked={fullRescan}
                      onChange={(e) => setFullRescan(e.target.checked)}
                    />
                    <span>Повторить ошибочные файлы</span>
                  </label>
                </div>

                <button
                  type="button"
                  onClick={handleStartDownload}
                  disabled={isRunning || selectedIds.size === 0}
                  className="mono-btn-primary px-3.5 py-1.5 text-xs flex items-center gap-1.5"
                >
                  <Download className="w-3.5 h-3.5" />
                  <span>Скачать выбранные ({selectedIds.size})</span>
                </button>
              </div>
            )}
          </div>

          {/* Live Sync Progress Card */}
          {progress.mode === "albums" &&
            (isRunning || progress.filesDownloaded > 0 || progress.state === "completed") && (
            <div className="mono-card p-4 space-y-3">
              <div className="flex items-center justify-between gap-2 flex-wrap">
                <div className="text-xs">
                  <span className="font-semibold">{syncStateLabel(progress.state)}</span>
                  {progress.currentPeerTitle && (
                    <span className="text-[var(--text-secondary)]">
                      {" "}
                      · {progress.currentPeerTitle} ({progress.peerIndex}/
                      {progress.peerTotal})
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-2">
                  {progress.state === "running" && (
                    <button
                      type="button"
                      onClick={() => api.syncPause().catch(() => {})}
                      className="mono-btn-secondary px-2.5 py-1 text-xs flex items-center gap-1"
                    >
                      <Pause className="w-3.5 h-3.5" />
                      <span>Пауза</span>
                    </button>
                  )}
                  {progress.state === "paused" && (
                    <button
                      type="button"
                      onClick={() => api.syncResume().catch(() => {})}
                      className="mono-btn-primary px-2.5 py-1 text-xs flex items-center gap-1"
                    >
                      <Play className="w-3.5 h-3.5" />
                      <span>Продолжить</span>
                    </button>
                  )}
                  {isRunning && (
                    <button
                      type="button"
                      onClick={() => api.syncStop().catch(() => {})}
                      className="mono-btn-secondary px-2.5 py-1 text-xs flex items-center gap-1"
                    >
                      <CircleStop className="w-3.5 h-3.5" />
                      <span>Стоп</span>
                    </button>
                  )}
                </div>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5 text-xs font-mono-num">
                <div className="mono-elevated p-2.5">
                  <div className="text-[10px] text-[var(--text-muted)]">Найдено фото</div>
                  <div className="text-sm font-semibold mt-0.5">
                    {progress.messagesSynced}
                  </div>
                </div>
                <div className="mono-elevated p-2.5">
                  <div className="text-[10px] text-[var(--text-muted)]">Скачано</div>
                  <div className="text-sm font-semibold mt-0.5">
                    {progress.filesDownloaded} / {progress.filesQueued}
                  </div>
                </div>
                <div className="mono-elevated p-2.5">
                  <div className="text-[10px] text-[var(--text-muted)]">Уже в архиве</div>
                  <div className="text-sm font-semibold mt-0.5">
                    {progress.filesSkipped}
                  </div>
                </div>
                <div className="mono-elevated p-2.5">
                  <div className="text-[10px] text-[var(--text-muted)]">Объём</div>
                  <div className="text-sm font-semibold mt-0.5">
                    {formatBytes(progress.bytesDownloaded)}
                  </div>
                </div>
                <div className="mono-elevated p-2.5">
                  <div className="text-[10px] text-[var(--text-muted)]">Осталось</div>
                  <div className="text-sm font-semibold mt-0.5">
                    {formatEta(progress.etaSeconds)}
                  </div>
                </div>
              </div>

              {logs.length > 0 && (
                <div className="mono-elevated p-2.5 max-h-28 overflow-y-auto font-mono-num text-[11px] space-y-1">
                  {logs.slice(-6).map((l, idx) => (
                    <div key={idx} className="text-[var(--text-secondary)] truncate">
                      {l.message}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* Remote Album Cards Grid */}
          {remoteAlbums.length > 0 ? (
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
              {remoteAlbums.map((album) => {
                const checked = selectedIds.has(album.albumId);
                return (
                  <button
                    key={album.albumId}
                    type="button"
                    onClick={() => toggleAlbum(album.albumId)}
                    className={`mono-card p-3 text-left transition-colors flex gap-3 items-start ${
                      checked
                        ? "border-[var(--accent)] bg-[var(--elevated)]"
                        : "hover:border-[var(--border-strong)]"
                    }`}
                  >
                    <div className="w-16 h-16 rounded-[4px] bg-[var(--bg)] border border-[var(--border)] overflow-hidden shrink-0 flex items-center justify-center">
                      {album.coverUrl ? (
                        <img
                          src={album.coverUrl}
                          alt={album.title}
                          className="w-full h-full object-cover"
                          loading="lazy"
                        />
                      ) : (
                        <ImageIcon className="w-5 h-5 text-[var(--text-muted)]" />
                      )}
                    </div>
                    <div className="flex-1 min-w-0">
                      <div className="flex items-start justify-between gap-2">
                        <span className="text-xs font-semibold truncate">
                          {album.title}
                        </span>
                        {checked ? (
                          <CheckSquare className="w-4 h-4 shrink-0 text-[var(--text-primary)]" />
                        ) : (
                          <Square className="w-4 h-4 shrink-0 text-[var(--text-muted)]" />
                        )}
                      </div>
                      <div className="flex items-center gap-1.5 mt-1 text-[11px] text-[var(--text-secondary)] font-mono-num">
                        <span>{album.size} фото</span>
                        {album.isSystem && (
                          <span className="px-1.5 py-0.5 text-[10px] border border-[var(--border)] rounded">
                            Системный
                          </span>
                        )}
                      </div>
                      {album.description && (
                        <p className="text-[11px] text-[var(--text-muted)] m-0 mt-1 line-clamp-1">
                          {album.description}
                        </p>
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="mono-card p-8 text-center text-xs text-[var(--text-muted)]">
              Нажмите «Показать альбомы», чтобы загрузить список своих альбомов (включая
              «Сохранённые фотографии», «Фотографии со стены» и «Фотографии профиля»), либо
              вставьте ссылку на нужную страницу или сообщество.
            </div>
          )}
        </div>
      )}

      {/* TAB 2: OFFLINE GALLERY */}
      {tab === "gallery" && (
        <div className="flex-1 flex overflow-hidden">
          <aside className="w-72 shrink-0 border-r border-[var(--border)] bg-[var(--surface)] overflow-y-auto p-3 space-y-1.5">
            {archivedAlbums.length === 0 ? (
              <div className="p-4 text-xs text-[var(--text-muted)] text-center">
                В локальном архиве пока нет скачанных фотоальбомов.
              </div>
            ) : (
              archivedAlbums.map((al) => {
                const key = albumKey(al.ownerId, al.albumId);
                const active = key === activeAlbumKey;
                const coverSrc =
                  archiveMediaUrl(al.coverLocalPath) ?? al.coverUrl ?? null;
                return (
                  <button
                    key={key}
                    type="button"
                    onClick={() => setActiveAlbumKey(key)}
                    className={`w-full p-2.5 rounded-[5px] border text-left transition-colors flex items-center gap-2.5 ${
                      active
                        ? "border-[var(--accent)] bg-[var(--elevated)]"
                        : "border-transparent hover:bg-[var(--subtle-hover)]"
                    }`}
                  >
                    <div className="w-10 h-10 rounded-[4px] bg-[var(--bg)] border border-[var(--border)] overflow-hidden shrink-0 flex items-center justify-center">
                      {coverSrc ? (
                        <img
                          src={coverSrc}
                          alt={al.title}
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        <ImageIcon className="w-4 h-4 text-[var(--text-muted)]" />
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="text-xs font-medium truncate">{al.title}</div>
                      <div className="text-[11px] text-[var(--text-muted)] truncate">
                        {al.ownerName} ·{" "}
                        <span className="font-mono-num">
                          {al.downloadedCount}/{al.size}
                        </span>
                      </div>
                    </div>
                  </button>
                );
              })
            )}
          </aside>

          <div className="flex-1 overflow-y-auto p-6 space-y-4">
            {activeArchivedAlbum ? (
              <>
                <div className="flex items-center justify-between gap-3 flex-wrap">
                  <div>
                    <h2 className="text-base font-semibold m-0">
                      {activeArchivedAlbum.title}
                    </h2>
                    <div className="text-xs text-[var(--text-secondary)] mt-0.5">
                      {activeArchivedAlbum.ownerName} · скачано{" "}
                      <span className="font-mono-num">
                        {activeArchivedAlbum.downloadedCount}
                      </span>{" "}
                      из{" "}
                      <span className="font-mono-num">{activeArchivedAlbum.size}</span>
                      {activeArchivedAlbum.lastSyncedAt && (
                        <span>
                          {" "}
                          · обновлено {formatTimestamp(activeArchivedAlbum.lastSyncedAt)}
                        </span>
                      )}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      api
                        .archiveOpenFolder(
                          `albums/owner_${activeArchivedAlbum.ownerId}/album_${activeArchivedAlbum.albumId}`
                        )
                        .catch(() => {})
                    }
                    className="mono-btn-secondary px-3 py-1.5 text-xs flex items-center gap-1.5"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    <span>Открыть папку альбома</span>
                  </button>
                </div>

                {loadingPhotos ? (
                  <div className="text-xs text-[var(--text-muted)]">
                    Загрузка фотографий...
                  </div>
                ) : photos.length === 0 ? (
                  <div className="mono-card p-8 text-center text-xs text-[var(--text-muted)]">
                    В этом альбоме нет скачанных файлов.
                  </div>
                ) : (
                  <>
                    <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-2.5">
                      {photos.map((photo, idx) => {
                        const src =
                          archiveMediaUrl(photo.localPath) ?? photo.url ?? null;
                        return (
                          <button
                            key={photo.id}
                            type="button"
                            onClick={() => setLightboxIdx(idx)}
                            className="group aspect-square rounded-[5px] border border-[var(--border)] bg-[var(--surface)] overflow-hidden relative hover:border-[var(--accent)] transition-colors"
                          >
                            {src ? (
                              <img
                                src={src}
                                alt={photo.text || `Фото ${photo.photoId}`}
                                className="w-full h-full object-cover"
                                loading="lazy"
                              />
                            ) : (
                              <div className="w-full h-full flex items-center justify-center text-[11px] text-[var(--text-muted)]">
                                Нет файла
                              </div>
                            )}
                          </button>
                        );
                      })}
                    </div>
                    {hasMorePhotos && (
                      <div className="pt-3 flex justify-center">
                        <button
                          type="button"
                          onClick={handleLoadMorePhotos}
                          disabled={loadingMorePhotos}
                          className="mono-btn-secondary px-4 py-1.5 text-xs"
                        >
                          {loadingMorePhotos
                            ? "Загрузка..."
                            : "Показать ещё фотографии"}
                        </button>
                      </div>
                    )}
                  </>
                )}
              </>
            ) : (
              <div className="mono-card p-8 text-center text-xs text-[var(--text-muted)]">
                Выберите альбом слева для офлайн-просмотра.
              </div>
            )}
          </div>
        </div>
      )}

      {/* TAB 3: SHA-256 DUPLICATES */}
      {tab === "duplicates" && (
        <div className="flex-1 overflow-y-auto p-6 space-y-4">
          <div className="mono-card p-4 flex items-center justify-between gap-4 flex-wrap">
            <div className="flex items-center gap-6 flex-wrap text-xs">
              <div>
                <div className="text-[11px] text-[var(--text-muted)]">
                  Групп одинаковых файлов
                </div>
                <div className="text-base font-semibold font-mono-num mt-0.5">
                  {duplicates?.totalGroups ?? 0}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-[var(--text-muted)]">
                  Лишних копий на диске
                </div>
                <div className="text-base font-semibold font-mono-num mt-0.5">
                  {duplicates?.totalDuplicateFiles ?? 0}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-[var(--text-muted)]">
                  Занято повторами
                </div>
                <div className="text-base font-semibold font-mono-num mt-0.5">
                  {formatBytes(duplicates?.totalWastedBytes ?? 0)}
                </div>
              </div>
            </div>

            <button
              type="button"
              onClick={loadDuplicates}
              disabled={loadingDuplicates}
              className="mono-btn-secondary px-3 py-1.5 text-xs flex items-center gap-1.5"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${loadingDuplicates ? "animate-spin" : ""}`}
              />
              <span>{loadingDuplicates ? "Проверка..." : "Пересчитать по SHA-256"}</span>
            </button>
          </div>

          {!duplicates || duplicates.groups.length === 0 ? (
            <div className="mono-card p-8 text-center text-xs text-[var(--text-muted)] flex flex-col items-center gap-2">
              <CopyCheck className="w-5 h-5" />
              <span>
                Дубликатов среди скачанных вложений чатов и фотоальбомов не обнаружено.
              </span>
            </div>
          ) : (
            <div className="space-y-3">
              {duplicates.groups.map((grp) => {
                const previewPath = grp.items.find((i) =>
                  /\.(jpg|jpeg|png|webp|gif)$/i.test(i.localPath)
                )?.localPath;
                const previewSrc = archiveMediaUrl(previewPath);
                return (
                  <div key={grp.sha256} className="mono-card p-4 space-y-2.5">
                    <div className="flex items-center justify-between gap-3 flex-wrap">
                      <div className="flex items-center gap-3">
                        {previewSrc && (
                          <img
                            src={previewSrc}
                            alt=""
                            className="w-10 h-10 rounded-[4px] object-cover border border-[var(--border)]"
                          />
                        )}
                        <div>
                          <div className="text-xs font-semibold">
                            {grp.count} копии · по {formatBytes(grp.sizeBytes)} каждая
                          </div>
                          <div className="text-[11px] text-[var(--text-muted)] font-mono-num">
                            SHA-256: {grp.sha256.slice(0, 16)}… · лишний объём{" "}
                            {formatBytes(grp.wastedBytes)}
                          </div>
                        </div>
                      </div>
                    </div>

                    <div className="space-y-1.5">
                      {grp.items.map((item, idx) => (
                        <div
                          key={`${item.localPath}-${idx}`}
                          className="mono-elevated px-3 py-2 flex items-center justify-between gap-3 text-xs"
                        >
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span className="px-1.5 py-0.5 text-[10px] border border-[var(--border)] rounded shrink-0">
                                {item.sourceKind === "album" ? "Альбом" : "Диалог"}
                              </span>
                              <span className="font-medium truncate">
                                {item.containerTitle}
                              </span>
                              {item.date && (
                                <span className="text-[11px] text-[var(--text-muted)] font-mono-num shrink-0">
                                  {formatTimestamp(item.date)}
                                </span>
                              )}
                            </div>
                            <div className="text-[11px] text-[var(--text-muted)] font-mono-num truncate mt-0.5">
                              {item.localPath}
                            </div>
                          </div>
                          <button
                            type="button"
                            onClick={() =>
                              api
                                .archiveOpenFolder(parentSubpath(item.localPath))
                                .catch(() => {})
                            }
                            className="mono-btn-secondary px-2.5 py-1 text-[11px] shrink-0"
                          >
                            Папка
                          </button>
                        </div>
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* Lightbox Modal */}
      {activePhoto && lightboxIdx !== null && (
        <div
          className="fixed inset-0 z-50 bg-black/85 flex flex-col justify-between p-4"
          onClick={() => setLightboxIdx(null)}
        >
          <div
            className="flex items-center justify-between text-xs text-white/80"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="font-mono-num">
              {(lightboxIdx ?? 0) + 1} / {photos.length} ·{" "}
              {formatTimestamp(activePhoto.date)}
              {activePhoto.width && activePhoto.height && (
                <span>
                  {" "}
                  · {activePhoto.width}×{activePhoto.height}
                </span>
              )}
              {activePhoto.sizeBytes && (
                <span> · {formatBytes(activePhoto.sizeBytes)}</span>
              )}
            </div>
            <button
              type="button"
              onClick={() => setLightboxIdx(null)}
              className="p-1.5 rounded hover:bg-white/10 text-white"
              aria-label="Закрыть просмотр"
            >
              <X className="w-5 h-5" />
            </button>
          </div>

          <div
            className="flex-1 flex items-center justify-center gap-4 min-h-0 my-2"
            onClick={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              disabled={lightboxIdx <= 0}
              onClick={() => setLightboxIdx((i) => (i !== null && i > 0 ? i - 1 : i))}
              className="p-2 rounded-full bg-white/10 text-white disabled:opacity-30 hover:bg-white/20"
              aria-label="Предыдущее фото"
            >
              <ChevronLeft className="w-5 h-5" />
            </button>

            <img
              src={archiveMediaUrl(activePhoto.localPath) ?? activePhoto.url ?? ""}
              alt={activePhoto.text || ""}
              className="max-h-full max-w-[85vw] object-contain rounded"
            />

            <button
              type="button"
              disabled={lightboxIdx + 1 >= photos.length}
              onClick={() =>
                setLightboxIdx((i) =>
                  i !== null && i + 1 < photos.length ? i + 1 : i
                )
              }
              className="p-2 rounded-full bg-white/10 text-white disabled:opacity-30 hover:bg-white/20"
              aria-label="Следующее фото"
            >
              <ChevronRight className="w-5 h-5" />
            </button>
          </div>

          <div
            className="text-center text-xs text-white/80 min-h-[1.25rem]"
            onClick={(e) => e.stopPropagation()}
          >
            {activePhoto.text}
          </div>
        </div>
      )}
    </div>
  );
};
