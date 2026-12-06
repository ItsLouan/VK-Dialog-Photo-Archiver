import { describe, expect, it } from "vitest";
import {
  archiveMediaUrl,
  downloadStatusLabel,
  formatBytes,
  formatDuration,
  formatEta,
  parseWaveform,
  peerTypeLabel,
  syncStateLabel,
} from "./format";

describe("format utilities", () => {
  it("formats byte sizes cleanly", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(15 * 1024 * 1024)).toBe("15 MB");
  });

  it("formats durations and ETAs", () => {
    expect(formatDuration(75)).toBe("1:15");
    expect(formatDuration(3661)).toBe("1:01:01");
    expect(formatEta(null)).toBe("—");
    expect(formatEta(125)).toBe("2м 5с");
  });

  it("parses waveform JSON safely with fallback", () => {
    expect(parseWaveform("[1,0,5]")).toEqual([1, 1, 5]);
    expect(parseWaveform("bad-json").length).toBeGreaterThan(4);
  });

  it("normalizes archive media URLs without leading slashes", () => {
    const url = archiveMediaUrl("media\\peer_1\\photos\\pic.jpg");
    expect(url).toContain("media/peer_1/photos/pic.jpg");
  });

  it("maps peer types, sync states, and download statuses to Russian labels", () => {
    expect(peerTypeLabel("user")).toBe("Личный чат");
    expect(peerTypeLabel("chat")).toBe("Беседа");
    expect(peerTypeLabel("group")).toBe("Сообщество");
    expect(syncStateLabel("idle")).toBe("Ожидание");
    expect(syncStateLabel("running")).toBe("Идёт загрузка");
    expect(downloadStatusLabel("downloaded")).toBe("Скачано");
    expect(downloadStatusLabel("metadata_only")).toBe("Только описание");
  });
});
