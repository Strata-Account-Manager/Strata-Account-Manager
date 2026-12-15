/**
 * Strata Liquid Glass Theme Engine supporting Strata Obsidian, Frosted Dusk, Alabaster Light,
 * automatic migration from legacy theme IDs, and legacy RAMTheme.ini color import.
 *
 * @version 1.0.2
 * Changelog:
 * - 1.0.2 (2026-12-15): Upgrade to the 3 Strata Liquid Glass themes (`strata-obsidian`, `frosted-dusk`, `alabaster-light`) driven via `data-theme` attribute with seamless migration from legacy localStorage keys.
 * - 1.0.1 (2026-12-15): Persist selected theme preset to localStorage and expose loadSavedThemePreset for cross-OS startup hydration.
 * - 1.0.0 (2026-12-13): Initial ThemeEngine with presets and INI color variable parser.
 */

export type ThemePresetId = 'strata-obsidian' | 'frosted-dusk' | 'alabaster-light';

export interface ThemePalette {
  id: ThemePresetId;
  label: string;
  shortLabel: string;
  subtitle: string;
  swatch: string;
  isLight: boolean;
}

export const THEME_PRESETS: ThemePalette[] = [
  {
    id: 'strata-obsidian',
    label: 'Strata Obsidian (Default)',
    shortLabel: 'Obsidian',
    subtitle: 'Deep obsidian frosted glass',
    swatch: 'linear-gradient(135deg, #0c1220, #38bdf8)',
    isLight: false,
  },
  {
    id: 'frosted-dusk',
    label: 'Frosted Dusk',
    shortLabel: 'Dusk',
    subtitle: 'Sapphire translucent dusk',
    swatch: 'linear-gradient(135deg, #172554, #818cf8)',
    isLight: false,
  },
  {
    id: 'alabaster-light',
    label: 'Alabaster Light',
    shortLabel: 'Alabaster',
    subtitle: 'Crisp porcelain daylight glass',
    swatch: 'linear-gradient(135deg, #f8fafc, #7dd3fc)',
    isLight: true,
  },
];

const THEME_STORAGE_KEY = 'sam.ui.v1:themePreset';

const LEGACY_MIGRATION: Record<string, ThemePresetId> = {
  'dark-minimalist': 'strata-obsidian',
  'midnight-violet': 'frosted-dusk',
  'slate-light': 'alabaster-light',
  obsidian: 'strata-obsidian',
  dusk: 'frosted-dusk',
  alabaster: 'alabaster-light',
};

export function loadSavedThemePreset(): ThemePresetId {
  try {
    const raw = typeof window !== 'undefined' ? window.localStorage.getItem(THEME_STORAGE_KEY) : null;
    if (!raw) return 'strata-obsidian';
    if (THEME_PRESETS.some((p) => p.id === raw)) return raw as ThemePresetId;
    if (raw in LEGACY_MIGRATION) return LEGACY_MIGRATION[raw];
  } catch {
    // Ignore storage restriction.
  }
  return 'strata-obsidian';
}

export function applyThemePreset(id: ThemePresetId): void {
  const preset = THEME_PRESETS.find((p) => p.id === id) ?? THEME_PRESETS[0];
  if (typeof document !== 'undefined') {
    const root = document.documentElement;
    // Clear any inline overrides left over from legacy RAMTheme.ini so preset CSS tokens apply cleanly.
    for (const key of ['--bg-base', '--surface', '--ink-1', '--accent', '--sam-bg', '--sam-surface', '--sam-ink', '--sam-blue']) {
      root.style.removeProperty(key);
    }
    root.dataset.theme = preset.id;
    root.style.colorScheme = preset.isLight ? 'light' : 'dark';
  }
  try {
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(THEME_STORAGE_KEY, preset.id);
    }
  } catch {
    // Ignore storage restriction.
  }
}

/**
 * Parses RGB or hex color entries from a legacy `RAMTheme.ini` file into CSS variables.
 */
export function importLegacyThemeIni(iniContent: string): number {
  const root = document.documentElement;
  const mapping: Record<string, string[]> = {
    backgroundcolor: ['--bg-base', '--sam-bg'],
    controlcolor: ['--surface', '--sam-surface'],
    textcolor: ['--ink-1', '--sam-ink'],
    accentcolor: ['--accent', '--sam-blue'],
  };

  let applied = 0;
  for (const rawLine of iniContent.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#') || line.startsWith(';') || line.startsWith('[')) continue;
    const eq = line.indexOf('=');
    if (eq <= 0) continue;
    const key = line.slice(0, eq).trim().toLowerCase();
    const rawVal = line.slice(eq + 1).trim();
    const cssVars = mapping[key];
    if (!cssVars) continue;

    let normalized: string | null = null;
    if (/^#[0-9a-fA-F]{6}$/.test(rawVal)) {
      normalized = rawVal;
    } else if (/^\d+\s*,\s*\d+\s*,\s*\d+$/.test(rawVal)) {
      normalized = `rgb(${rawVal})`;
    }
    if (normalized) {
      for (const cssVar of cssVars) root.style.setProperty(cssVar, normalized);
      applied += 1;
    }
  }
  return applied;
}
