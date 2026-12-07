/** A staff member's console preferences: the server keeps only the keys they changed. */
export type ThemeMode = 'light' | 'dark' | 'system';
export type Density = 'comfortable' | 'compact';
export type LayoutMode = 'side' | 'top' | 'mix';
export type RowRefresh = 'row' | 'table';

export interface Preferences {
  theme: ThemeMode;
  primary_color: string;
  density: Density;
  layout: LayoutMode;
  show_breadcrumb: boolean;
  show_tabs: boolean;
  tab_cache: boolean;
  pinned_tabs: string[];
  row_refresh: RowRefresh;
  /** `auto` follows the browser. */
  locale: string;
}
export type StoredPreferences = Partial<Preferences>;

export const MAX_PINNED_TABS = 12;
const CHOICES: Record<string, readonly string[]> = {
  theme: ['light', 'dark', 'system'],
  density: ['comfortable', 'compact'],
  layout: ['side', 'top', 'mix'],
  row_refresh: ['row', 'table'],
};
const FLAGS = ['show_breadcrumb', 'show_tabs', 'tab_cache'];
const COLOR = /^#[0-9a-f]{6}$/;
const LOCALE = /^(auto|[a-z]{2,3}(-[A-Z]{2})?)$/;
const ROUTE = /^[a-z0-9][a-z0-9_.:-]{0,63}$/;

/** Keeps only well-formed known keys, so an old or edited local copy can never break the shell. */
export function sanitize(raw: unknown): StoredPreferences {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
    if (CHOICES[key]) {
      if (CHOICES[key].includes(value as string)) out[key] = value;
    } else if (FLAGS.includes(key)) {
      if (typeof value === 'boolean') out[key] = value;
    } else if (key === 'primary_color') {
      if (typeof value === 'string' && COLOR.test(value)) out[key] = value;
    } else if (key === 'locale') {
      if (typeof value === 'string' && LOCALE.test(value)) out[key] = value;
    } else if (key === 'pinned_tabs' && Array.isArray(value)) {
      const names = value.filter((v): v is string => typeof v === 'string' && ROUTE.test(v));
      out[key] = [...new Set(names)].slice(0, MAX_PINNED_TABS);
    }
  }
  return out as StoredPreferences;
}

/** Drops keys equal to the default, so a later change of the deployment default reaches them. */
export function prune(defaults: Preferences, stored: StoredPreferences): StoredPreferences {
  return Object.fromEntries(
    Object.entries(stored).filter(
      ([key, value]) =>
        JSON.stringify(value) !== JSON.stringify(defaults[key as keyof Preferences]),
    ),
  ) as StoredPreferences;
}

export function effective(defaults: Preferences, stored: StoredPreferences): Preferences {
  return { ...defaults, ...stored };
}

/** Mixes `hex` toward white (`ratio` > 0) or black (`ratio` < 0). */
export function shade(hex: string, ratio: number): string {
  const target = ratio > 0 ? 255 : 0;
  const weight = Math.min(Math.abs(ratio), 1);
  const channels = [1, 3, 5].map((i) => {
    const value = parseInt(hex.slice(i, i + 2), 16);
    return Math.round(value + (target - value) * weight)
      .toString(16)
      .padStart(2, '0');
  });
  return '#' + channels.join('');
}
