/**
 * Theme engine supporting Dark Minimalist, Midnight Violet, Clean Light, and legacy RAMTheme.ini import.
 *
 * @version 1.0.1
 * Changelog:
 * - 1.0.1 (2026-12-15): Persist selected theme preset to localStorage and expose loadSavedThemePreset for cross-OS startup hydration.
 * - 1.0.0 (2026-12-13): Initial ThemeEngine with presets and INI color variable parser.
 */

export type ThemePresetId = 'dark-minimalist' | 'midnight-violet' | 'slate-light';

export interface ThemePalette {
  id: ThemePresetId;
  label: string;
  tokens: Record<string, string>;
}

export const THEME_PRESETS: ThemePalette[] = [
  {
    id: 'dark-minimalist',
    label: 'Dark Minimalist (Default)',
    tokens: {
      '--sam-bg': '#050608',
      '--sam-surface': '#101116',
      '--sam-surface-elevated': '#16171d',
      '--sam-surface-hover': '#1c1e26',
      '--sam-ink': '#f5f5f7',
      '--sam-blue': '#7fb2ff',
      '--sam-purple': '#c7b8ff',
    },
  },
  {
    id: 'midnight-violet',
    label: 'Midnight Violet',
    tokens: {
      '--sam-bg': '#07060d',
      '--sam-surface': '#12101d',
      '--sam-surface-elevated': '#1a1729',
      '--sam-surface-hover': '#242038',
      '--sam-ink': '#f5f4ff',
      '--sam-blue': '#96b4ff',
      '--sam-purple': '#d4b5ff',
    },
  },
  {
    id: 'slate-light',
    label: 'Clean Light',
    tokens: {
      '--sam-bg': '#f4f6fa',
      '--sam-surface': '#ffffff',
      '--sam-surface-elevated': '#eef1f7',
      '--sam-surface-hover': '#e5eaf4',
      '--sam-ink': '#11131a',
      '--sam-blue': '#2563eb',
      '--sam-purple': '#7c3aed',
    },
  },
];

const THEME_STORAGE_KEY = 'sam.ui.v1:themePreset';

export function loadSavedThemePreset(): ThemePresetId {
  try {
    const raw = typeof window !== 'undefined' ? window.localStorage.getItem(THEME_STORAGE_KEY) : null;
    if (raw && THEME_PRESETS.some((p) => p.id === raw)) {
      return raw as ThemePresetId;
    }
  } catch {
    // Ignore storage restriction.
  }
  return 'dark-minimalist';
}

export function applyThemePreset(id: ThemePresetId): void {
  const preset = THEME_PRESETS.find((p) => p.id === id) ?? THEME_PRESETS[0];
  const root = document.documentElement;
  for (const [key, value] of Object.entries(preset.tokens)) {
    root.style.setProperty(key, value);
  }
  root.style.colorScheme = id === 'slate-light' ? 'light' : 'dark';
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
  const mapping: Record<string, string> = {
    backgroundcolor: '--sam-bg',
    controlcolor: '--sam-surface',
    textcolor: '--sam-ink',
    accentcolor: '--sam-blue',
  };

  let applied = 0;
  for (const rawLine of iniContent.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#') || line.startsWith(';') || line.startsWith('[')) continue;
    const eq = line.indexOf('=');
    if (eq <= 0) continue;
    const key = line.slice(0, eq).trim().toLowerCase();
    const rawVal = line.slice(eq + 1).trim();
    const cssVar = mapping[key];
    if (!cssVar) continue;

    if (/^#[0-9a-fA-F]{6}$/.test(rawVal)) {
      root.style.setProperty(cssVar, rawVal);
      applied += 1;
    } else if (/^\d+\s*,\s*\d+\s*,\s*\d+$/.test(rawVal)) {
      root.style.setProperty(cssVar, `rgb(${rawVal})`);
      applied += 1;
    }
  }
  return applied;
}
