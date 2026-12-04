import React, { useEffect, useState } from "react";
import { Download, Search } from "lucide-react";
import { api } from "../api/tauri";
import { VoicePlayer } from "../components/VoicePlayer";
import type { PeerRecord, VoiceMessageItemDto } from "../types/archive";
import { formatError, formatTimestamp } from "../utils/format";

export const VoiceHubView: React.FC = () => {
  const [peers, setPeers] = useState<PeerRecord[]>([]);
  const [peerId, setPeerId] = useState<number | null>(null);
  const [transcriptFilter, setTranscriptFilter] = useState<string>("all");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<VoiceMessageItemDto[]>([]);
  const [loading, setLoading] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    api.archiveListPeers().then(setPeers).catch(() => {});
  }, []);

  const loadVoice = async () => {
    setLoading(true);
    try {
      const list = await api.archiveListVoiceMessages({
        peerId,
        transcriptFilter,
        query: query.trim() || null,
        limit: 500,
      });
      setItems(list);
    } catch (e) {
      setNotice(formatError(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadVoice();
  }, [peerId, transcriptFilter]);

  const handleExportTranscripts = async (format: "txt" | "md" | "json") => {
    try {
      const res = await api.archiveExportTranscripts(peerId, format);
      setNotice(`Выгружено расшифровок: ${res.itemsExported} → ${res.path}`);
    } catch (e) {
      setNotice(formatError(e));
    }
  };

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden p-5 gap-4">
      <div className="flex items-center justify-between flex-wrap gap-3">
        <div>
          <h1 className="text-lg font-semibold m-0">Голосовые сообщения и расшифровки</h1>
          <p className="text-xs text-[var(--text-secondary)] m-0 mt-0.5">
            Воспроизведение скачанных ГС (1x–2x), поиск по тексту расшифровок и пакетная выгрузка
          </p>
        </div>

        <div className="flex items-center gap-1.5">
          {(["txt", "md", "json"] as const).map((fmt) => (
            <button
              key={fmt}
              type="button"
              onClick={() => handleExportTranscripts(fmt)}
              className="mono-btn-secondary text-xs px-2.5 py-1.5 flex items-center gap-1"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Экспорт .{fmt}</span>
            </button>
          ))}
        </div>
      </div>

      {/* Filters */}
      <div className="mono-card p-3 flex items-center gap-2.5 flex-wrap">
        <div className="relative flex-1 min-w-[220px]">
          <Search className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-2.5" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && loadVoice()}
            placeholder="Поиск по тексту расшифровки ГС..."
            className="mono-input w-full pl-8 pr-3 py-1.5 text-xs"
          />
        </div>

        <select
          value={peerId ?? ""}
          onChange={(e) => setPeerId(e.target.value ? Number(e.target.value) : null)}
          className="mono-input px-2.5 py-1.5 text-xs"
        >
          <option value="">Все диалоги</option>
          {peers.map((p) => (
            <option key={p.peerId} value={p.peerId}>
              {p.title}
            </option>
          ))}
        </select>

        <select
          value={transcriptFilter}
          onChange={(e) => setTranscriptFilter(e.target.value)}
          className="mono-input px-2.5 py-1.5 text-xs"
        >
          <option value="all">Все голосовые</option>
          <option value="with_transcript">Только с расшифровкой</option>
          <option value="without_transcript">Без расшифровки</option>
        </select>

        <button type="button" onClick={loadVoice} className="mono-btn-primary text-xs px-3 py-1.5">
          Применить
        </button>
      </div>

      {notice && (
        <div className="mono-card px-3.5 py-2 text-xs flex items-center justify-between">
          <span>{notice}</span>
          <button type="button" onClick={() => setNotice(null)}>
            ✕
          </button>
        </div>
      )}

      {/* Voice List */}
      <div className="flex-1 overflow-y-auto space-y-2.5 pr-1">
        {loading ? (
          <div className="text-xs text-[var(--text-muted)] p-4">Загрузка голосовых сообщений...</div>
        ) : items.length === 0 ? (
          <div className="mono-card p-8 text-center text-xs text-[var(--text-muted)]">
            Голосовые сообщения не найдены.
          </div>
        ) : (
          items.map((item) => (
            <div key={item.attachmentId} className="mono-card p-3.5 space-y-2">
              <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                <span>
                  <strong className="text-[var(--text-primary)]">{item.senderName}</strong> ·{" "}
                  {item.peerTitle}
                </span>
                <span className="font-mono-num">
                  {item.transcript ? "Расшифровано" : "Без расшифровки"} ·{" "}
                  {formatTimestamp(item.date)}
                </span>
              </div>
              <VoicePlayer
                compact
                track={{
                  attachmentId: item.attachmentId,
                  localPath: item.localPath,
                  durationSec: item.durationSec,
                  waveformJson: item.waveformJson,
                  transcript: item.transcript,
                  transcriptState: item.transcriptState,
                }}
              />
            </div>
          ))
        )}
      </div>
    </div>
  );
};
