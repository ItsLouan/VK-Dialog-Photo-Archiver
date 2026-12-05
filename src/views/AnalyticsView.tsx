import React, { useEffect, useMemo, useState } from "react";
import { api } from "../api/tauri";
import type { DialogAnalyticsDto, PeerRecord } from "../types/archive";
import {
  buildTimelineSeries,
  extractTimelineYears,
  summarizeTimeline,
  type TimelineMode,
} from "../utils/analytics";
import { formatBytes, formatDuration, formatTimestamp, mediaTypeLabel } from "../utils/format";

const WEEKDAYS = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

export const AnalyticsView: React.FC = () => {
  const [peers, setPeers] = useState<PeerRecord[]>([]);
  const [peerId, setPeerId] = useState<number | null>(null);
  const [data, setData] = useState<DialogAnalyticsDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [timelineMode, setTimelineMode] = useState<TimelineMode>("12m");
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);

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

  const availableYears = useMemo(
    () => extractTimelineYears(data?.timeline ?? []),
    [data?.timeline]
  );

  useEffect(() => {
    if (!data) return;
    setHoveredKey(null);
    setTimelineMode(data.timeline.length > 12 ? "12m" : "all");
  }, [data]);

  const series = useMemo(
    () => buildTimelineSeries(data?.timeline ?? [], timelineMode),
    [data?.timeline, timelineMode]
  );

  const summary = useMemo(() => summarizeTimeline(series), [series]);

  const hoveredBar = useMemo(
    () => (hoveredKey ? series.find((b) => b.key === hoveredKey) ?? null : null),
    [hoveredKey, series]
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

  const labelStep = series.length <= 18 ? 1 : series.length <= 36 ? 2 : 3;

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

          {/* Full-width Monthly Activity */}
          <div className="mono-card p-4 space-y-3">
            <div className="flex items-start justify-between flex-wrap gap-3">
              <div>
                <div className="text-xs font-semibold">Активность по месяцам</div>
                <div className="font-mono-num text-[11px] text-[var(--text-secondary)] mt-0.5">
                  {hoveredBar ? (
                    <>
                      <span>{hoveredBar.fullLabel}: </span>
                      <span className="text-[var(--text-primary)] font-semibold">
                        {hoveredBar.count} сообщ.
                      </span>
                    </>
                  ) : series.length > 0 ? (
                    <>
                      Всего: {summary.total} · В среднем:{" "}
                      {summary.average}/{timelineMode === "years" ? "год" : "мес"}
                      {summary.peak
                        ? ` · Пик: ${summary.peak.fullLabel} (${summary.peak.count})`
                        : ""}
                    </>
                  ) : (
                    "Нет временных данных"
                  )}
                </div>
              </div>

              {data.timeline.length > 0 && (
                <div className="flex items-center flex-wrap gap-1">
                  {(
                    [
                      { id: "12m", label: "12 мес." },
                      { id: "all", label: "Все" },
                      { id: "years", label: "По годам" },
                    ] as const
                  ).map((tab) => {
                    const active = timelineMode === tab.id;
                    return (
                      <button
                        key={tab.id}
                        type="button"
                        onClick={() => setTimelineMode(tab.id)}
                        className={`px-2 py-1 rounded-[4px] text-[11px] font-medium transition-colors ${
                          active
                            ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                            : "mono-btn-secondary text-[var(--text-secondary)]"
                        }`}
                      >
                        {tab.label}
                      </button>
                    );
                  })}
                  {availableYears.slice(0, 6).map((yr) => {
                    const active = timelineMode === yr;
                    return (
                      <button
                        key={yr}
                        type="button"
                        onClick={() => setTimelineMode(yr)}
                        className={`px-2 py-1 rounded-[4px] font-mono-num text-[11px] transition-colors ${
                          active
                            ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                            : "mono-btn-secondary text-[var(--text-secondary)]"
                        }`}
                      >
                        {yr}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {series.length === 0 ? (
              <div className="text-xs text-[var(--text-muted)] py-6">Нет временных данных</div>
            ) : (
              <div className="flex gap-2.5 items-stretch">
                {/* Y-axis scale */}
                <div className="w-9 shrink-0 h-44 flex flex-col justify-between items-end pr-1 font-mono-num text-[10px] text-[var(--text-muted)] select-none">
                  <span>{summary.maxCount}</span>
                  <span>{Math.round(summary.maxCount / 2)}</span>
                  <span>0</span>
                </div>

                {/* Scrollable Plot + X-axis */}
                <div className="flex-1 min-w-0 overflow-x-auto pb-1">
                  <div className="min-w-full">
                    {/* Bar Area */}
                    <div className="relative h-44 flex items-end gap-1.5 border-b border-[var(--border)]">
                      {/* Horizontal reference gridlines */}
                      <div className="pointer-events-none absolute inset-0 flex flex-col justify-between">
                        <div className="border-t border-dashed border-[var(--border)] opacity-60" />
                        <div className="border-t border-dashed border-[var(--border)] opacity-60" />
                        <div />
                      </div>

                      {series.map((pt) => {
                        const isPeak = summary.peak?.key === pt.key;
                        const isHovered = hoveredKey === pt.key;
                        const hPct =
                          pt.count === 0
                            ? 2
                            : Math.max(4, Math.round((pt.count / summary.maxCount) * 100));
                        const showCountAbove =
                          pt.count > 0 && (series.length <= 14 || isHovered || isPeak);

                        return (
                          <div
                            key={pt.key}
                            onMouseEnter={() => setHoveredKey(pt.key)}
                            onMouseLeave={() => setHoveredKey(null)}
                            title={`${pt.fullLabel}: ${pt.count}`}
                            className="relative z-10 flex-1 min-w-[22px] max-w-[44px] h-full flex flex-col justify-end items-center cursor-default"
                          >
                            {showCountAbove && (
                              <span className="font-mono-num text-[9px] text-[var(--text-secondary)] mb-0.5 leading-none">
                                {pt.count}
                              </span>
                            )}
                            <div
                              className="w-full max-w-[28px] rounded-t-[3px] transition-all"
                              style={{
                                height: `${hPct}%`,
                                backgroundColor: "var(--accent)",
                                opacity:
                                  pt.count === 0
                                    ? 0.15
                                    : isHovered || isPeak
                                      ? 1
                                      : 0.78,
                              }}
                            />
                          </div>
                        );
                      })}
                    </div>

                    {/* X-axis Labels (separate row so labels never clip) */}
                    <div className="flex items-start gap-1.5 pt-1.5">
                      {series.map((pt, idx) => {
                        const showLabel =
                          idx % labelStep === 0 || idx === series.length - 1;
                        return (
                          <div
                            key={pt.key}
                            className="flex-1 min-w-[22px] max-w-[44px] flex flex-col items-center text-center"
                          >
                            <span className="font-mono-num text-[10px] text-[var(--text-secondary)] leading-tight whitespace-nowrap">
                              {showLabel ? pt.label : ""}
                            </span>
                            {pt.yearMarker && (
                              <span className="font-mono-num text-[9px] text-[var(--text-muted)] leading-tight mt-0.5">
                                {pt.yearMarker}
                              </span>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* Row 2: Heatmap + Attachment Breakdown */}
          <div className="grid grid-cols-12 gap-4">
            <div className="col-span-7 mono-card p-4 space-y-3">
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

            <div className="col-span-5 mono-card p-4 space-y-2.5">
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
          </div>

          {/* Row 3: Participants + Top Keywords */}
          <div className="grid grid-cols-12 gap-4 pb-4">
            <div className="col-span-7 mono-card p-4 space-y-2.5">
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

            <div className="col-span-5 mono-card p-4 space-y-2.5">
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
