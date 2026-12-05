// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import {
  ALL_THEME_IDS,
  applyThemeClass,
  getNextThemeId,
  normalizeThemeId,
} from "./themes";

describe("theme presets", () => {
  it("normalizes unknown theme names to dark", () => {
    expect(normalizeThemeId("monokai")).toBe("monokai");
    expect(normalizeThemeId("monokai-pink")).toBe("monokai-pink");
    expect(normalizeThemeId("unknown-theme")).toBe("dark");
    expect(normalizeThemeId(undefined)).toBe("dark");
  });

  it("cycles cleanly through all 10 themes", () => {
    expect(ALL_THEME_IDS).toHaveLength(10);
    expect(getNextThemeId("dark")).toBe("light");
    expect(getNextThemeId("light")).toBe("monokai");
    expect(getNextThemeId("monokai")).toBe("monokai-pink");
    expect(getNextThemeId("solarized-light")).toBe("dark");
  });

  it("applies only the active theme class on documentElement", () => {
    applyThemeClass("monokai-pink");
    expect(document.documentElement.classList.contains("monokai-pink")).toBe(true);
    applyThemeClass("dracula");
    expect(document.documentElement.classList.contains("monokai-pink")).toBe(false);
    expect(document.documentElement.classList.contains("dracula")).toBe(true);
  });
});
