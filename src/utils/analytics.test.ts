import { describe, expect, it } from "vitest";
import {
  buildTimelineSeries,
  extractTimelineYears,
  summarizeTimeline,
} from "./analytics";

describe("monthly analytics helpers", () => {
  const sample = [
    { month: "2024-11", count: 15 },
    { month: "2025-01", count: 40 },
    { month: "2025-03", count: 80 },
    { month: "2026-02", count: 25 },
  ];

  it("extracts unique years in descending order", () => {
    expect(extractTimelineYears(sample)).toEqual(["2026", "2025", "2024"]);
  });

  it("zero-fills all 12 months when filtering by a specific year", () => {
    const bars = buildTimelineSeries(sample, "2025");
    expect(bars).toHaveLength(12);
    expect(bars[0]).toMatchObject({
      key: "2025-01",
      label: "Янв",
      fullLabel: "Январь 2025",
      yearMarker: "2025",
      count: 40,
    });
    expect(bars[1]).toMatchObject({
      key: "2025-02",
      label: "Фев",
      count: 0,
    });
    expect(bars[2].count).toBe(80);
  });

  it("builds a 12-month rolling window ending at the latest month", () => {
    const bars = buildTimelineSeries(sample, "12m");
    expect(bars).toHaveLength(12);
    expect(bars[0].key).toBe("2025-03");
    expect(bars[0].yearMarker).toBe("2025");
    expect(bars[10].key).toBe("2026-01");
    expect(bars[10].yearMarker).toBe("2026");
    expect(bars[11].key).toBe("2026-02");
    expect(bars[11].count).toBe(25);
  });

  it("aggregates totals by year in years mode", () => {
    const bars = buildTimelineSeries(sample, "years");
    expect(bars.map((b) => [b.key, b.count])).toEqual([
      ["2024", 15],
      ["2025", 120],
      ["2026", 25],
    ]);
  });

  it("computes total, average, activeMonths, and peak summary", () => {
    const bars = buildTimelineSeries(sample, "2025");
    const summary = summarizeTimeline(bars);
    expect(summary.total).toBe(120);
    expect(summary.average).toBe(10);
    expect(summary.activeMonths).toBe(2);
    expect(summary.peak?.key).toBe("2025-03");
    expect(summary.maxCount).toBe(80);
  });
});
