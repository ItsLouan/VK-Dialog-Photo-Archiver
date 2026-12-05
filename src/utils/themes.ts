export type ThemeId =
  | "dark"
  | "light"
  | "monokai"
  | "monokai-pink"
  | "dracula"
  | "nord"
  | "tokyo-night"
  | "catppuccin"
  | "gruvbox"
  | "solarized-light";

export interface ThemePreset {
  id: ThemeId;
  name: string;
  shortName: string;
  isLight: boolean;
  preview: [string, string, string];
}

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: "dark",
    name: "Obsidian Dark",
    shortName: "Dark",
    isLight: false,
    preview: ["#09090b", "#18181b", "#ffffff"],
  },
  {
    id: "light",
    name: "Paper Light",
    shortName: "Light",
    isLight: true,
    preview: ["#ffffff", "#f4f4f5", "#09090b"],
  },
  {
    id: "monokai",
    name: "Monokai",
    shortName: "Monokai",
    isLight: false,
    preview: ["#1e1f1c", "#272822", "#a6e22e"],
  },
  {
    id: "monokai-pink",
    name: "Monokai Pink",
    shortName: "Monokai Pink",
    isLight: false,
    preview: ["#1e1c1f", "#272429", "#ff4f93"],
  },
  {
    id: "dracula",
    name: "Dracula",
    shortName: "Dracula",
    isLight: false,
    preview: ["#1e1f29", "#282a36", "#bd93f9"],
  },
  {
    id: "nord",
    name: "Nord",
    shortName: "Nord",
    isLight: false,
    preview: ["#242933", "#2e3440", "#88c0d0"],
  },
  {
    id: "tokyo-night",
    name: "Tokyo Night",
    shortName: "Tokyo Night",
    isLight: false,
    preview: ["#16161e", "#1a1b26", "#7aa2f7"],
  },
  {
    id: "catppuccin",
    name: "Catppuccin Mocha",
    shortName: "Catppuccin",
    isLight: false,
    preview: ["#181825", "#1e1e2e", "#cba6f7"],
  },
  {
    id: "gruvbox",
    name: "Gruvbox Dark",
    shortName: "Gruvbox",
    isLight: false,
    preview: ["#1d2021", "#282828", "#fabd2f"],
  },
  {
    id: "solarized-light",
    name: "Solarized Light",
    shortName: "Solarized",
    isLight: true,
    preview: ["#eee8d5", "#fdf6e3", "#268bd2"],
  },
];

export const ALL_THEME_IDS: ThemeId[] = THEME_PRESETS.map((t) => t.id);

export function normalizeThemeId(raw: string | undefined | null): ThemeId {
  if (raw && (ALL_THEME_IDS as string[]).includes(raw)) {
    return raw as ThemeId;
  }
  return "dark";
}

export function getThemePreset(raw: string | undefined | null): ThemePreset {
  const id = normalizeThemeId(raw);
  return THEME_PRESETS.find((t) => t.id === id) ?? THEME_PRESETS[0];
}

export function getNextThemeId(current: string | undefined | null): ThemeId {
  const id = normalizeThemeId(current);
  const idx = ALL_THEME_IDS.indexOf(id);
  return ALL_THEME_IDS[(idx + 1) % ALL_THEME_IDS.length];
}

export function applyThemeClass(theme: string | undefined | null): void {
  const id = normalizeThemeId(theme);
  const root = document.documentElement;
  root.classList.remove(...ALL_THEME_IDS);
  root.classList.add(id);
}
