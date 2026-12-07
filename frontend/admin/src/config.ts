import type { Preferences } from '@/utils/preferences';

/** Deployment defaults: what everyone sees until they change it in their own preferences. */
const preferenceDefaults: Preferences = {
  theme: 'light',
  primary_color: '#315de5',
  density: 'comfortable',
  layout: 'side',
  show_breadcrumb: true,
  show_tabs: true,
  tab_cache: false,
  pinned_tabs: [],
  row_refresh: 'table',
  locale: 'auto',
};

export const appConfig = {
  name: 'Flare 管理后台',
  subtitle: 'FLARE ADMIN',
  storagePrefix: 'flare_admin',
  homeRoute: 'overview',
  preferenceDefaults,
  /** Preset primary colors; the preferences page also accepts any custom color. */
  primaryColors: ['#315de5', '#722ed1', '#13a8a8', '#18a058', '#f0a020', '#d03050'],
};
