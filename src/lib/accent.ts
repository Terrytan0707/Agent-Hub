export const DEFAULT_ACCENT = "#10b981";
export const DEFAULT_THEME_PRESET = "emerald";

export interface AccentPreset {
  name: string;
  hex: string;
}

export interface ThemePreset {
  id: string;
  nameZh: string;
  nameEn: string;
  descZh: string;
  descEn: string;
  mode: "dark" | "light";
  bg: string;
  surface: string;
  elevated: string;
  field: string;
  border: string;
  borderStrong: string;
  accent: string;
}

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: "emerald",
    nameZh: "翡翠曜黑",
    nameEn: "Emerald",
    descZh: "中性曜黑基底与翡翠绿强调",
    descEn: "Neutral obsidian dark with emerald accent",
    mode: "dark",
    bg: "#141414",
    surface: "#202020",
    elevated: "#282828",
    field: "#262626",
    border: "#2e2e2e",
    borderStrong: "#3d3d3d",
    accent: "#10b981",
  },
  {
    id: "titanium",
    nameZh: "钛黑青蓝",
    nameEn: "Titanium",
    descZh: "冷调钛灰深底与聚合蓝高光",
    descEn: "Cool titanium dark with cobalt accent",
    mode: "dark",
    bg: "#12151a",
    surface: "#1c2128",
    elevated: "#252b34",
    field: "#222730",
    border: "#2e3642",
    borderStrong: "#3d4858",
    accent: "#1466b8",
  },
  {
    id: "forge",
    nameZh: "碳黑机械橙",
    nameEn: "Forge",
    descZh: "暖炭黑质感与工业橙点缀",
    descEn: "Warm carbon dark with forge orange",
    mode: "dark",
    bg: "#141312",
    surface: "#201e1c",
    elevated: "#2a2724",
    field: "#262320",
    border: "#332f2b",
    borderStrong: "#443e39",
    accent: "#f97316",
  },
  {
    id: "daylight",
    nameZh: "晨白蓝图",
    nameEn: "Blueprint",
    descZh: "清爽浅灰白底与聚合蓝强调",
    descEn: "Crisp daylight neutral with cobalt blue",
    mode: "light",
    bg: "#f4f4f4",
    surface: "#ffffff",
    elevated: "#ededed",
    field: "#efefef",
    border: "#dfdfdf",
    borderStrong: "#cdcdcd",
    accent: "#1466b8",
  },
];

export const ACCENT_PRESETS: AccentPreset[] = [
  { name: "翡翠绿", hex: "#10b981" },
  { name: "聚合蓝", hex: "#1466b8" },
  { name: "琥珀橙", hex: "#f59e0b" },
  { name: "珊瑚红", hex: "#f43f5e" },
  { name: "钴蓝", hex: "#3b82f6" },
  { name: "靛青", hex: "#06b6d4" },
  { name: "松石青", hex: "#14b8a6" },
  { name: "暖陶", hex: "#ea580c" },
];

export function normalizeHex(raw: string): string | null {
  const cleaned = raw.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(cleaned)) {
    const [a, b, c] = cleaned.toLowerCase();
    return `#${a}${a}${b}${b}${c}${c}`;
  }
  if (/^[0-9a-fA-F]{6}$/.test(cleaned)) {
    return `#${cleaned.toLowerCase()}`;
  }
  return null;
}

function hexToRgb(hex: string): [number, number, number] {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return (
    "#" +
    [clamp(r), clamp(g), clamp(b)]
      .map((v) => v.toString(16).padStart(2, "0"))
      .join("")
  );
}

function mixRgb(
  a: [number, number, number],
  b: [number, number, number],
  t: number,
): [number, number, number] {
  return [
    a[0] + (b[0] - a[0]) * t,
    a[1] + (b[1] - a[1]) * t,
    a[2] + (b[2] - a[2]) * t,
  ];
}

function relativeLuminance([r, g, b]: [number, number, number]): number {
  const toLinear = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

export function applyAccentToRoot(hex: string, theme: "dark" | "light"): string {
  const safe = normalizeHex(hex) ?? DEFAULT_ACCENT;
  const rgb = hexToRgb(safe);
  const lum = relativeLuminance(rgb);

  let accentRgb = rgb;
  if (theme === "dark" && lum < 0.35) {
    accentRgb = mixRgb(rgb, [255, 255, 255], 0.14);
  } else if (theme === "light" && lum > 0.35) {
    accentRgb = mixRgb(rgb, [0, 0, 0], 0.16);
  }

  let strongRgb = rgb;
  if (theme === "light" && lum > 0.7) {
    strongRgb = mixRgb(rgb, [0, 0, 0], 0.22);
  }

  const strongLum = relativeLuminance(strongRgb);
  const fg = strongLum > 0.42 ? "#0b0e14" : "#ffffff";
  const softAlpha = theme === "dark" ? 0.14 : 0.1;

  const root = document.documentElement.style;
  root.setProperty("--accent", rgbToHex(...accentRgb));
  root.setProperty("--accent-strong", rgbToHex(...strongRgb));
  root.setProperty("--accent-fg", fg);
  root.setProperty("--accent-soft", `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${softAlpha})`);
  return safe;
}

export function applyThemePreset(
  presetId: string,
  accentOverride?: string,
  modeOverride?: "dark" | "light",
): { preset: ThemePreset; accent: string; mode: "dark" | "light" } {
  const preset = THEME_PRESETS.find((p) => p.id === presetId) ?? THEME_PRESETS[0];
  const mode = modeOverride ?? preset.mode;
  document.documentElement.dataset.theme = mode;
  const root = document.documentElement.style;
  if (mode === preset.mode) {
    root.setProperty("--bg", preset.bg);
    root.setProperty("--surface", preset.surface);
    root.setProperty("--surface-elevated", preset.elevated);
    root.setProperty("--field-surface", preset.field);
    root.setProperty("--border", preset.border);
    root.setProperty("--border-strong", preset.borderStrong);
  } else {
    root.removeProperty("--bg");
    root.removeProperty("--surface");
    root.removeProperty("--surface-elevated");
    root.removeProperty("--field-surface");
    root.removeProperty("--border");
    root.removeProperty("--border-strong");
  }
  const accent = applyAccentToRoot(accentOverride ?? preset.accent, mode);
  return { preset, accent, mode };
}
