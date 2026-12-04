import { describe, expect, it } from "vitest";
import {
  archiveMediaUrl,
  formatBytes,
  formatDuration,
  formatEta,
  parseWaveform,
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
});
