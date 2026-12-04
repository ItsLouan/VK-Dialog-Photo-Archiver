import React, { useEffect, useMemo, useState } from "react";
import { api } from "../api/tauri";
import type { DialogAnalyticsDto, PeerRecord } from "../types/archive";
import { formatBytes, formatDuration, formatTimestamp, mediaTypeLabel } from "../utils/format";

const WEEKDAYS = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

export const AnalyticsView: React.FC = () => {
  const [peers, setPeers] = useState<PeerRecord[]>([]);
  const [peerId, setPeerId] = useState<number | null>(null);
  const [data, setData] = useState<DialogAnalyticsDto | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    api.archiveListPeers().then(setPeers).catch(() => {});
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api
      .archiveGetAnalytics(peerId)
      .then((res) => {
        if (!cancelled) setData(res);
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [peerId]);

  const maxTimeline = useMemo(
    () => Math.max(1, ...(data?.timeline.map((t) => t.count) ?? [1])),
    [data]
  );

  const maxHeat = useMemo(
    () => Math.max(1, ...(data?.heatmap.map((h) => h.count) ?? [1])),
    [data]
  );

  const maxParticipant = useMemo(
    () => Math.max(1, ...(data?.participants.map((p) => p.messageCount) ?? [1])),
    [data]
  );

  const maxKeyword = useMemo(
    () => Math.max(1, ...(data?.topKeywords.map((k) => k.count) ?? [1])),
    [data]
  );

  const voicePct =
    data && data.voiceStats.totalCount > 0
      ? Math.round((data.voiceStats.transcribedCount / data.voiceStats.totalCount) * 100)
      : 0;

  return (
    <div className="flex-1 flex flex-col h-full overflow-y-auto p-5 gap-4">
      <div className="flex items-center justify-between flex-wrap gap-3">
        <div>
          <h1 className="text-lg font-semibold m-0">Анализатор переписок</h1>
          <p className="text-xs text-[var(--text-secondary)] m-0 mt-0.5">
            Статистика активности, тепловая карта 7×24, участники, объём медиа и частые слова
          </p>
        </div>

        <select
          value={peerId ?? ""}
          onChange={(e) => setPeerId(e.target.value ? Number(e.target.value) : null)}
          className="mono-input px-3 py-1.5 text-xs min-w-[220px]"
        >
          <option value="">Весь архив</option>
          {peers.map((p) => (
            <option key={p.peerId} value={p.peerId}>
              {p.title}
            </option>
          ))}
        </select>
      </div>

      {loading || !data ? (
        <div className="mono-card p-8 text-xs text-[var(--text-muted)]">
          {loading ? "Расчёт аналитики..." : "Нет данных для анализа."}
        </div>
      ) : (
        <>
          {/* KPI Grid */}
          <div className="grid grid-cols-5 gap-3">
            <div className="mono-card p-3.5">
              <div className="text-[11px] text-[var(--text-muted)]">Сообщений</div>
              <div className="font-mono-num text-xl font-semibold mt-1">{data.totalMessages}</div>
              <div className="font-mono-num text-[10px] text-[var(--text-muted)] mt-1 truncate">
                с {formatTimestamp(data.firstDate)}
              </div>
            </div>
            <div className="mono-card p-3.5">
              <div className="text-[11px] text-[var(--text-muted)]">Вложений</div>
              <div className="font-mono-num text-xl font-semibold mt-1">{data.totalAttachments}</div>
              <div className="font-mono-num text-[10px] text-[var(--text-muted)] mt-1 truncate">
                по {formatTimestamp(data.lastDate)}
              </div>
            </div>
            <div className="mono-card p-3.5">
              <div className="text-[11px] text-[var(--text-muted)]">Занято на диске</div>
              <div className="font-mono-num text-xl font-semibold mt-1">
                {formatBytes(data.totalSizeBytes)}
              </div>
              <div className="text-[10px] text-[var(--text-muted)] mt-1">локальный архив</div>
            </div>
            <div className="mono-card p-3.5">
              <div className="text-[11px] text-[var(--text-muted)]">Голосовые (ГС)</div>
              <div className="font-mono-num text-xl font-semibold mt-1">
                {data.voiceStats.totalCount}
              </div>
              <div className="font-mono-num text-[10px] text-[var(--text-muted)] mt-1">
                всего {formatDuration(data.voiceStats.totalDurationSec)}
              </div>
            </div>
            <div className="mono-card p-3.5">
              <div className="text-[11px] text-[var(--text-muted)]">Расшифровано ГС</div>
              <div className="font-mono-num text-xl font-semibold mt-1">{voicePct}%</div>
              <div className="font-mono-num text-[10px] text-[var(--text-muted)] mt-1">
                {data.voiceStats.transcribedCount} из {data.voiceStats.totalCount}
              </div>
            </div>
          </div>

          {/* Timeline + Heatmap */}
          <div className="grid grid-cols-12 gap-4">
            <div className="col-span-6 mono-card p-4 space-y-3">
              <div className="text-xs font-semibold">Активность по месяцам</div>
              {data.timeline.length === 0 ? (
                <div className="text-xs text-[var(--text-muted)]">Нет временных данных</div>
              ) : (
                <div className="flex items-end gap-1.5 h-40 pt-4 overflow-x-auto">
                  {data.timeline.map((pt) => {
                    const hPct = Math.max(4, Math.round((pt.count / maxTimeline) * 100));
                    return (
                      <div
                        key={pt.month}
                        className="flex-1 min-w-[18px] h-full flex flex-col justify-end items-center gap-1"
                        title={`${pt.month}: ${pt.count}`}
                      >
                        <div
                          className="w-full bg-[var(--accent)] rounded-t-xs transition-all"
                          style={{ height: `${hPct}%` }}
                        />
                        <span className="font-mono-num text-[9px] text-[var(--text-muted)] rotate-[-45deg] origin-top-left translate-y-2 whitespace-nowrap">
                          {pt.month.slice(2)}
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            <div className="col-span-6 mono-card p-4 space-y-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold">Тепловая карта (7 × 24)</span>
                <span className="font-mono-num text-[10px] text-[var(--text-muted)]">UTC</span>
              </div>
              <div className="space-y-1">
                {WEEKDAYS.map((day, wd) => (
                  <div key={day} className="flex items-center gap-1.5">
                    <span className="font-mono-num text-[10px] text-[var(--text-muted)] w-5">
                      {day}
                    </span>
                    <div
                      className="flex-1 grid gap-[2px]"
                      style={{ gridTemplateColumns: "repeat(24, minmax(0, 1fr))" }}
                    >
                      {Array.from({ length: 24 }, (_, hr) => {
                        const cell = data.heatmap.find(
                          (c) => c.weekday === wd && c.hour === hr
                        );
                        const cnt = cell?.count ?? 0;
                        const opacity =
                          cnt === 0 ? 0.06 : Math.min(1, 0.2 + (cnt / maxHeat) * 0.8);
                        return (
                          <div
                            key={hr}
                            title={`${day} ${String(hr).padStart(2, "0")}:00 — ${cnt}`}
                            className="h-4 rounded-[2px]"
                            style={{
                              backgroundColor: "var(--accent)",
                              opacity,
                            }}
                          />
                        );
                      })}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          </div>

          {/* Participants, Attachments, Top Keywords */}
          <div className="grid grid-cols-12 gap-4 pb-4">
            <div className="col-span-5 mono-card p-4 space-y-2.5">
              <div className="text-xs font-semibold">Участники</div>
              <div className="space-y-2">
                {data.participants.map((p) => {
                  const pct = Math.round((p.messageCount / maxParticipant) * 100);
                  return (
                    <div key={p.fromId} className="space-y-1">
                      <div className="flex items-center justify-between text-xs">
                        <span className="truncate pr-2">{p.name}</span>
                        <span className="font-mono-num text-[11px] text-[var(--text-secondary)] shrink-0">
                          {p.messageCount} · ГС {p.voiceCount}
                        </span>
                      </div>
                      <div className="h-1 bg-[var(--bg)] rounded-full overflow-hidden">
                        <div className="h-full bg-[var(--accent)]" style={{ width: `${pct}%` }} />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>

            <div className="col-span-4 mono-card p-4 space-y-2.5">
              <div className="text-xs font-semibold">Типы вложений и объём</div>
              <div className="divide-y divide-[var(--border)]">
                {data.attachmentBreakdown.map((a) => (
                  <div
                    key={a.attType}
                    className="py-1.5 flex items-center justify-between text-xs"
                  >
                    <span>{mediaTypeLabel(a.attType)}</span>
                    <span className="font-mono-num text-[11px] text-[var(--text-secondary)]">
                      {a.downloadedCount}/{a.count} · {formatBytes(a.totalBytes)}
                    </span>
                  </div>
                ))}
              </div>
            </div>

            <div className="col-span-3 mono-card p-4 space-y-2.5">
              <div className="text-xs font-semibold">Частые слова</div>
              <div className="space-y-1.5">
                {data.topKeywords.slice(0, 12).map((kw) => {
                  const pct = Math.round((kw.count / maxKeyword) * 100);
                  return (
                    <div key={kw.word} className="space-y-0.5">
                      <div className="flex justify-between text-[11px]">
                        <span className="truncate">{kw.word}</span>
                        <span className="font-mono-num text-[var(--text-muted)]">{kw.count}</span>
                      </div>
                      <div className="h-1 bg-[var(--bg)] rounded-full overflow-hidden">
                        <div className="h-full bg-[var(--border-strong)]" style={{ width: `${pct}%` }} />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        </>
      )}
    </div>
  );
};
