import React, { useEffect, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Download, FileText, FolderOpen, Search, X } from "lucide-react";
import { api } from "../api/tauri";
import { VoicePlayer } from "../components/VoicePlayer";
import type {
  AttachmentDto,
  MessageDto,
  PeerRecord,
  SearchHitDto,
} from "../types/archive";
import {
  archiveMediaUrl,
  downloadStatusLabel,
  formatBytes,
  formatError,
  formatTimestamp,
  mediaTypeLabel,
  peerTypeLabel,
} from "../utils/format";

export const ExplorerView: React.FC = () => {
  const [peers, setPeers] = useState<PeerRecord[]>([]);
  const [selectedPeer, setSelectedPeer] = useState<number | null>(null);
  const [messages, setMessages] = useState<MessageDto[]>([]);
  const [attFilter, setAttFilter] = useState<string>("all");

  const [searchText, setSearchText] = useState("");
  const [searchScope, setSearchScope] = useState<"all" | "message" | "transcript">("all");
  const [searchHits, setSearchHits] = useState<SearchHitDto[] | null>(null);

  const [lightboxAtt, setLightboxAtt] = useState<AttachmentDto | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [hasMore, setHasMore] = useState(false);

  const listParentRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .archiveListPeers()
      .then((list) => {
        if (cancelled) return;
        setPeers(list);
        if (list.length > 0 && selectedPeer === null) {
          setSelectedPeer(list[0].peerId);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (selectedPeer === null) return;
    let cancelled = false;
    setLoading(true);
    api
      .archiveGetMessages(
        selectedPeer,
        500,
        0,
        attFilter === "all" ? null : attFilter
      )
      .then((rows) => {
        if (cancelled) return;
        setMessages(rows);
        setHasMore(rows.length >= 500);
      })
      .catch((e) => {
        if (!cancelled) setNotice(formatError(e));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedPeer, attFilter]);

  useEffect(() => {
    if (!lightboxAtt) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setLightboxAtt(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lightboxAtt]);

  const handleLoadMoreMessages = async () => {
    if (selectedPeer === null || loadingMore || !hasMore) return;
    setLoadingMore(true);
    try {
      const older = await api.archiveGetMessages(
        selectedPeer,
        500,
        messages.length,
        attFilter === "all" ? null : attFilter
      );
      setMessages((prev) => {
        const seen = new Set(prev.map((m) => m.id));
        return [...prev, ...older.filter((m) => !seen.has(m.id))];
      });
      setHasMore(older.length >= 500);
    } catch (e) {
      setNotice(formatError(e));
    } finally {
      setLoadingMore(false);
    }
  };

  const handleSearch = async () => {
    const q = searchText.trim();
    if (!q) {
      setSearchHits(null);
      return;
    }
    setLoading(true);
    try {
      const hits = await api.archiveSearchFts({
        query: q,
        peerId: selectedPeer,
        sourceKind: searchScope,
        attType: attFilter,
        limit: 200,
      });
      setSearchHits(hits);
    } catch (e) {
      setNotice(formatError(e));
    } finally {
      setLoading(false);
    }
  };

  const handleExport = async (format: "json" | "html") => {
    if (selectedPeer === null) return;
    try {
      const res = await api.archiveExportDialog(selectedPeer, format);
      setNotice(`Экспортировано ${res.itemsExported} сообщений → ${res.path}`);
    } catch (e) {
      setNotice(formatError(e));
    }
  };

  const rowVirtualizer = useVirtualizer({
    count: messages.length,
    getScrollElement: () => listParentRef.current,
    estimateSize: () => 130,
    overscan: 6,
  });

  const activePeerObj = peers.find((p) => p.peerId === selectedPeer);

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      {/* Top FTS5 Search & Filter Bar */}
      <div className="px-5 py-3 border-b border-[var(--border)] bg-[var(--surface)] flex items-center gap-2.5 flex-wrap">
        <div className="relative flex-1 min-w-[240px]">
          <Search className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-2.5" />
          <input
            type="text"
            value={searchText}
            onChange={(e) => {
              setSearchText(e.target.value);
              if (!e.target.value.trim()) setSearchHits(null);
            }}
            onKeyDown={(e) => e.key === "Enter" && handleSearch()}
            placeholder="Поиск по сообщениям и голосовым..."
            className="mono-input w-full pl-8 pr-8 py-1.5 text-xs"
          />
          {searchText && (
            <button
              type="button"
              onClick={() => {
                setSearchText("");
                setSearchHits(null);
              }}
              className="absolute right-2.5 top-2 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        <select
          value={searchScope}
          onChange={(e) => setSearchScope(e.target.value as "all" | "message" | "transcript")}
          className="mono-input px-2.5 py-1.5 text-xs"
        >
          <option value="all">Везде</option>
          <option value="message">Сообщения</option>
          <option value="transcript">Расшифровки ГС</option>
        </select>

        <select
          value={attFilter}
          onChange={(e) => setAttFilter(e.target.value)}
          className="mono-input px-2.5 py-1.5 text-xs"
        >
          <option value="all">Все вложения</option>
          <option value="photo">Фото</option>
          <option value="audio_message">Голосовые</option>
          <option value="doc">Документы</option>
          <option value="video">Видео</option>
          <option value="audio">Аудио</option>
        </select>

        <button type="button" onClick={handleSearch} className="mono-btn-primary text-xs px-3 py-1.5">
          Найти
        </button>

        {selectedPeer !== null && (
          <div className="flex items-center gap-1.5 ml-auto">
            <button
              type="button"
              onClick={() => handleExport("html")}
              className="mono-btn-secondary text-xs px-2.5 py-1.5 flex items-center gap-1"
            >
              <Download className="w-3.5 h-3.5" />
              <span>HTML</span>
            </button>
            <button
              type="button"
              onClick={() => handleExport("json")}
              className="mono-btn-secondary text-xs px-2.5 py-1.5 flex items-center gap-1"
            >
              <Download className="w-3.5 h-3.5" />
              <span>JSON</span>
            </button>
          </div>
        )}
      </div>

      {notice && (
        <div className="px-5 py-2 text-xs bg-[var(--elevated)] border-b border-[var(--border)] flex items-center justify-between">
          <span>{notice}</span>
          <button type="button" onClick={() => setNotice(null)}>
            ✕
          </button>
        </div>
      )}

      {/* Split Pane: Peers Left + Feed/Search Hits Right */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        <div className="w-64 shrink-0 border-r border-[var(--border)] bg-[var(--surface)] overflow-y-auto divide-y divide-[var(--border)]">
          {peers.length === 0 ? (
            <div className="p-4 text-xs text-[var(--text-muted)]">
              Архив пока пуст. Выполните синхронизацию или импортируйте ZIP-архив VK.
            </div>
          ) : (
            peers.map((p) => {
              const active = p.peerId === selectedPeer;
              return (
                <button
                  key={p.peerId}
                  type="button"
                  onClick={() => {
                    setSelectedPeer(p.peerId);
                    setSearchHits(null);
                  }}
                  className={`w-full px-3.5 py-2.5 text-left transition-colors ${
                    active
                      ? "bg-[var(--elevated)] border-l-2 border-l-[var(--accent)]"
                      : "hover:bg-[var(--subtle-hover)]"
                  }`}
                >
                  <div className="text-xs font-medium truncate">{p.title}</div>
                  <div className="flex items-center justify-between font-mono-num text-[10px] text-[var(--text-muted)] mt-1">
                    <span>{peerTypeLabel(p.peerType)}</span>
                    <span>{p.messageCount} сообщ.</span>
                  </div>
                </button>
              );
            })
          )}
        </div>

        {/* Right Feed */}
        <div className="flex-1 min-w-0 flex flex-col overflow-hidden">
          {activePeerObj && (
            <div className="px-5 py-2.5 border-b border-[var(--border)] flex items-center justify-between">
              <div className="text-xs font-semibold">
                {activePeerObj.title}{" "}
                <span className="font-mono-num text-[var(--text-muted)] font-normal">
                  · id {activePeerObj.peerId}
                </span>
              </div>
              <button
                type="button"
                onClick={() => api.archiveOpenFolder(`media/peer_${activePeerObj.peerId}`)}
                className="mono-btn-secondary text-[11px] px-2.5 py-1 flex items-center gap-1"
              >
                <FolderOpen className="w-3 h-3" />
                <span>Открыть папку</span>
              </button>
            </div>
          )}

          {searchHits !== null ? (
            <div className="flex-1 overflow-y-auto p-5 space-y-2.5">
              <div className="flex items-center justify-between text-xs text-[var(--text-secondary)]">
                <span>Найдено совпадений: {searchHits.length}</span>
                <button
                  type="button"
                  onClick={() => setSearchHits(null)}
                  className="mono-btn-secondary px-2.5 py-1 text-xs"
                >
                  Вернуться к ленте
                </button>
              </div>
              {searchHits.map((h, i) => (
                <div key={`${h.messageId}-${h.sourceKind}-${i}`} className="mono-card p-3.5 space-y-1.5">
                  <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                    <span>
                      <strong className="text-[var(--text-primary)]">{h.senderName}</strong> ·{" "}
                      {h.peerTitle}
                    </span>
                    <span className="font-mono-num">
                      {h.sourceKind === "transcript" ? "[Расшифровка ГС] " : ""}
                      {formatTimestamp(h.date)}
                    </span>
                  </div>
                  <p className="text-xs m-0 text-[var(--text-secondary)]">
                    {h.snippet.split(/(\[\[.*?\]\])/g).map((part, idx) =>
                      part.startsWith("[[") && part.endsWith("]]") ? (
                        <mark
                          key={idx}
                          className="bg-[var(--accent)] text-[var(--accent-fg)] px-0.5 rounded-xs"
                        >
                          {part.slice(2, -2)}
                        </mark>
                      ) : (
                        <span key={idx}>{part}</span>
                      )
                    )}
                  </p>
                </div>
              ))}
            </div>
          ) : loading ? (
            <div className="p-8 text-xs text-[var(--text-muted)]">Загрузка сообщений...</div>
          ) : (
            <div ref={listParentRef} className="flex-1 overflow-y-auto px-5 py-3">
              <div
                style={{
                  height: `${rowVirtualizer.getTotalSize()}px`,
                  width: "100%",
                  position: "relative",
                }}
              >
                {rowVirtualizer.getVirtualItems().map((vRow) => {
                  const m = messages[vRow.index];
                  if (!m) return null;
                  return (
                    <div
                      key={m.id}
                      ref={rowVirtualizer.measureElement}
                      data-index={vRow.index}
                      style={{
                        position: "absolute",
                        top: 0,
                        left: 0,
                        width: "100%",
                        transform: `translateY(${vRow.start}px)`,
                      }}
                      className="pb-2.5"
                    >
                      <div className="mono-card p-3.5 space-y-2">
                        <div className="flex items-center justify-between text-[11px]">
                          <span className="font-semibold">
                            {m.senderName}
                            {m.isOutgoing && (
                              <span className="ml-1.5 text-[10px] text-[var(--text-muted)] font-normal">
                                Вы
                              </span>
                            )}
                          </span>
                          <span className="font-mono-num text-[var(--text-muted)]">
                            {formatTimestamp(m.date)}
                          </span>
                        </div>

                        {m.body && (
                          <p className="text-xs leading-relaxed whitespace-pre-wrap m-0">
                            {m.body}
                          </p>
                        )}

                        {m.attachments.length > 0 && (
                          <div className="space-y-2 pt-1">
                            {m.attachments.map((att) => {
                              const mediaUrl = archiveMediaUrl(att.localPath);
                              const previewUrl = archiveMediaUrl(att.previewLocalPath);
                              const isConvertedHeic =
                                att.attType === "doc" &&
                                Boolean(att.metadataJson?.includes('"convertedFromHeic":true'));
                              const isImageDoc =
                                att.attType === "doc" &&
                                (att.mimeType?.startsWith("image/") ||
                                  ["jpg", "jpeg", "png", "webp", "gif"].includes(
                                    (att.ext ?? "").toLowerCase()
                                  ));

                              if (
                                (att.attType === "photo" ||
                                  att.attType === "sticker" ||
                                  att.attType === "graffiti" ||
                                  isImageDoc) &&
                                mediaUrl
                              ) {
                                return (
                                  <button
                                    key={att.id}
                                    type="button"
                                    onClick={() => setLightboxAtt(att)}
                                    className="relative inline-block mr-2 border border-[var(--border)] rounded overflow-hidden hover:border-[var(--accent)] transition-colors"
                                  >
                                    <img
                                      src={mediaUrl}
                                      alt={att.title || att.attType}
                                      className="max-h-44 max-w-60 object-cover block"
                                      loading="lazy"
                                    />
                                    {isConvertedHeic && (
                                      <span className="absolute bottom-1 right-1 px-1.5 py-0.5 text-[9px] font-mono-num bg-black/80 text-white rounded">
                                        JPG
                                      </span>
                                    )}
                                  </button>
                                );
                              }
                              if (att.attType === "video") {
                                if (mediaUrl && (att.ext === "mp4" || att.ext === "webm")) {
                                  return (
                                    <div key={att.id} className="mono-elevated p-2.5 space-y-2 max-w-md">
                                      <video
                                        controls
                                        preload="metadata"
                                        poster={previewUrl ?? undefined}
                                        src={mediaUrl}
                                        className="w-full max-h-64 rounded bg-black"
                                      />
                                      <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                                        <span className="truncate">{att.title || "Видео"}</span>
                                        <span className="font-mono-num shrink-0">
                                          {formatBytes(att.sizeBytes)}
                                        </span>
                                      </div>
                                    </div>
                                  );
                                }
                                return (
                                  <div
                                    key={att.id}
                                    className="mono-elevated p-2.5 flex items-center justify-between gap-3 text-xs"
                                  >
                                    <div className="flex items-center gap-2.5 min-w-0">
                                      {previewUrl && (
                                        <img
                                          src={previewUrl}
                                          alt={att.title || "video"}
                                          className="w-16 h-10 object-cover rounded border border-[var(--border)] shrink-0"
                                        />
                                      )}
                                      <div className="min-w-0">
                                        <div className="truncate font-medium">
                                          {att.title || "Видеозапись"}
                                        </div>
                                        <div className="font-mono-num text-[10px] text-[var(--text-muted)]">
                                          {mediaUrl
                                            ? `${att.ext?.toUpperCase() || "VIDEO"} · ${formatBytes(att.sizeBytes)}`
                                            : downloadStatusLabel(att.downloadStatus)}
                                        </div>
                                      </div>
                                    </div>
                                    {mediaUrl && (
                                      <button
                                        type="button"
                                        onClick={() =>
                                          api.archiveOpenFolder(`media/peer_${att.peerId}/video`)
                                        }
                                        className="mono-btn-secondary px-2.5 py-1 text-[11px] shrink-0"
                                      >
                                        Открыть папку
                                      </button>
                                    )}
                                  </div>
                                );
                              }
                              if (att.attType === "audio_message") {
                                return (
                                  <VoicePlayer
                                    key={att.id}
                                    track={{
                                      attachmentId: att.id,
                                      localPath: att.localPath,
                                      durationSec: att.durationSec,
                                      waveformJson: att.waveformJson,
                                      transcript: att.transcript,
                                      transcriptState: att.transcriptState,
                                      senderName: m.senderName,
                                      dateLabel: formatTimestamp(m.date),
                                    }}
                                  />
                                );
                              }
                              return (
                                <div
                                  key={att.id}
                                  className="mono-elevated px-3 py-2 text-xs flex items-center justify-between gap-3"
                                >
                                  <span className="flex items-center gap-2 truncate">
                                    <FileText className="w-3.5 h-3.5 text-[var(--text-muted)] shrink-0" />
                                    <span className="font-mono-num text-[10px] uppercase text-[var(--text-muted)]">
                                      [{mediaTypeLabel(att.attType)}]
                                    </span>
                                    <span className="truncate">{att.title || "Вложение"}</span>
                                  </span>
                                  <span className="font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">
                                    {att.sizeBytes
                                      ? formatBytes(att.sizeBytes)
                                      : downloadStatusLabel(att.downloadStatus)}
                                  </span>
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
              {hasMore && (
                <div className="py-4 text-center">
                  <button
                    type="button"
                    disabled={loadingMore}
                    onClick={handleLoadMoreMessages}
                    className="mono-btn-secondary text-xs px-4 py-1.5"
                  >
                    {loadingMore ? "Загрузка..." : "Загрузить более старые сообщения"}
                  </button>
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      {/* Monochrome Lightbox Modal */}
      {lightboxAtt && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Просмотр изображения"
          className="fixed inset-0 z-50 bg-black/85 flex items-center justify-center p-6"
          onClick={() => setLightboxAtt(null)}
        >
          <div
            className="mono-card max-w-4xl max-h-[90vh] flex flex-col overflow-hidden"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="px-4 py-2.5 border-b border-[var(--border)] flex items-center justify-between text-xs">
              <span className="font-mono-num truncate">
                {lightboxAtt.localPath || lightboxAtt.attType} ·{" "}
                {formatBytes(lightboxAtt.sizeBytes)}
              </span>
              <button
                type="button"
                onClick={() => setLightboxAtt(null)}
                className="mono-btn-secondary px-2 py-1 text-xs"
              >
                Закрыть
              </button>
            </div>
            <div className="p-4 flex items-center justify-center overflow-auto bg-black">
              {archiveMediaUrl(lightboxAtt.localPath) && (
                <img
                  src={archiveMediaUrl(lightboxAtt.localPath)!}
                  alt={lightboxAtt.title || "photo"}
                  className="max-h-[75vh] max-w-full object-contain"
                />
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
