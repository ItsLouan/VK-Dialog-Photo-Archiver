import type { TimelinePoint } from "../types/archive";

export const MONTHS_SHORT = [
  "Янв",
  "Фев",
  "Мар",
  "Апр",
  "Май",
  "Июн",
  "Июл",
  "Авг",
  "Сен",
  "Окт",
  "Ноя",
  "Дек",
];

export const MONTHS_FULL = [
  "Январь",
  "Февраль",
  "Март",
  "Апрель",
  "Май",
  "Июнь",
  "Июль",
  "Август",
  "Сентябрь",
  "Октябрь",
  "Ноябрь",
  "Декабрь",
];

export interface TimelineBar {
  key: string;
  label: string;
  fullLabel: string;
  yearMarker?: string;
  count: number;
  isCurrentYearStart?: boolean;
}

export type TimelineMode = "12m" | "all" | "years" | (string & {});

export interface TimelineSummary {
  total: number;
  average: number;
  activeMonths: number;
  peak: TimelineBar | null;
  maxCount: number;
}

const YM_RE = /^(\d{4})-(\d{2})$/;

function parseYm(ym: string): { year: number; month: number } | null {
  const m = YM_RE.exec(ym);
  if (!m) return null;
  const year = Number(m[1]);
  const month = Number(m[2]);
  if (month < 1 || month > 12) return null;
  return { year, month };
}

function formatYm(year: number, month: number): string {
  return `${year}-${String(month).padStart(2, "0")}`;
}

function addMonths(year: number, month: number, delta: number): { year: number; month: number } {
  const total = year * 12 + (month - 1) + delta;
  const nextYear = Math.floor(total / 12);
  const nextMonth = ((total % 12) + 12) % 12 + 1;
  return { year: nextYear, month: nextMonth };
}

function monthDiff(a: { year: number; month: number }, b: { year: number; month: number }): number {
  return (b.year - a.year) * 12 + (b.month - a.month);
}

export function extractTimelineYears(timeline: TimelinePoint[]): string[] {
  const years = new Set<string>();
  for (const pt of timeline) {
    const parsed = parseYm(pt.month);
    if (parsed) years.add(String(parsed.year));
  }
  return Array.from(years).sort((a, b) => Number(b) - Number(a));
}

export function buildTimelineSeries(
  timeline: TimelinePoint[],
  mode: TimelineMode
): TimelineBar[] {
  if (timeline.length === 0) return [];

  const countsByYm = new Map<string, number>();
  const countsByYear = new Map<number, number>();
  const validMonths: { year: number; month: number; ym: string }[] = [];

  for (const pt of timeline) {
    const parsed = parseYm(pt.month);
    if (!parsed) continue;
    countsByYm.set(pt.month, (countsByYm.get(pt.month) ?? 0) + pt.count);
    countsByYear.set(parsed.year, (countsByYear.get(parsed.year) ?? 0) + pt.count);
    validMonths.push({ ...parsed, ym: pt.month });
  }

  if (validMonths.length === 0) return [];
  validMonths.sort((a, b) => a.year - b.year || a.month - b.month);

  if (/^\d{4}$/.test(mode)) {
    const year = Number(mode);
    const bars: TimelineBar[] = [];
    for (let m = 1; m <= 12; m += 1) {
      const ym = formatYm(year, m);
      bars.push({
        key: ym,
        label: MONTHS_SHORT[m - 1],
        fullLabel: `${MONTHS_FULL[m - 1]} ${year}`,
        yearMarker: m === 1 ? String(year) : undefined,
        count: countsByYm.get(ym) ?? 0,
        isCurrentYearStart: m === 1,
      });
    }
    return bars;
  }

  if (mode === "years") {
    const years = Array.from(countsByYear.keys()).sort((a, b) => a - b);
    const minY = years[0];
    const maxY = years[years.length - 1];
    const list =
      maxY - minY <= 20
        ? Array.from({ length: maxY - minY + 1 }, (_, i) => minY + i)
        : years;
    return list.map((y) => ({
      key: String(y),
      label: String(y),
      fullLabel: `${y} год`,
      count: countsByYear.get(y) ?? 0,
    }));
  }

  if (mode === "12m") {
    const last = validMonths[validMonths.length - 1];
    const bars: TimelineBar[] = [];
    for (let i = -11; i <= 0; i += 1) {
      const cur = addMonths(last.year, last.month, i);
      const ym = formatYm(cur.year, cur.month);
      const isJan = cur.month === 1;
      bars.push({
        key: ym,
        label: MONTHS_SHORT[cur.month - 1],
        fullLabel: `${MONTHS_FULL[cur.month - 1]} ${cur.year}`,
        yearMarker: bars.length === 0 || isJan ? String(cur.year) : undefined,
        count: countsByYm.get(ym) ?? 0,
        isCurrentYearStart: isJan,
      });
    }
    return bars;
  }

  // mode === "all"
  const first = validMonths[0];
  const last = validMonths[validMonths.length - 1];
  const span = monthDiff(first, last);
  if (span <= 60) {
    const bars: TimelineBar[] = [];
    for (let i = 0; i <= span; i += 1) {
      const cur = addMonths(first.year, first.month, i);
      const ym = formatYm(cur.year, cur.month);
      const isJan = cur.month === 1;
      bars.push({
        key: ym,
        label: MONTHS_SHORT[cur.month - 1],
        fullLabel: `${MONTHS_FULL[cur.month - 1]} ${cur.year}`,
        yearMarker: i === 0 || isJan ? String(cur.year) : undefined,
        count: countsByYm.get(ym) ?? 0,
        isCurrentYearStart: isJan,
      });
    }
    return bars;
  }

  return validMonths.map((cur, idx) => {
    const isJan = cur.month === 1;
    return {
      key: cur.ym,
      label: MONTHS_SHORT[cur.month - 1],
      fullLabel: `${MONTHS_FULL[cur.month - 1]} ${cur.year}`,
      yearMarker: idx === 0 || isJan ? String(cur.year) : undefined,
      count: countsByYm.get(cur.ym) ?? 0,
      isCurrentYearStart: isJan,
    };
  });
}

export function summarizeTimeline(series: TimelineBar[]): TimelineSummary {
  if (series.length === 0) {
    return { total: 0, average: 0, activeMonths: 0, peak: null, maxCount: 1 };
  }
  let total = 0;
  let activeMonths = 0;
  let peak: TimelineBar | null = null;

  for (const bar of series) {
    total += bar.count;
    if (bar.count > 0) activeMonths += 1;
    if (!peak || bar.count > peak.count) {
      peak = bar;
    }
  }

  return {
    total,
    average: Math.round(total / series.length),
    activeMonths,
    peak: peak && peak.count > 0 ? peak : null,
    maxCount: Math.max(1, ...series.map((b) => b.count)),
  };
}
