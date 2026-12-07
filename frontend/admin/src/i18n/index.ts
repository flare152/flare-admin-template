import { computed, watch } from 'vue';
import { createI18n } from 'vue-i18n';
import * as adapters from 'naive-ui/es/locales/index';
import config from './config.json';
const catalogs = import.meta.glob<Record<string, string>>('./locales/*.json', {
  eager: true,
  import: 'default',
});
const adapterMap = adapters as unknown as Record<string, unknown>;
export const languages = Object.fromEntries(
  Object.entries(config.languages).map(([tag, entry]) => {
    const messages = catalogs[`./locales/${tag}.json`];
    if (!messages) throw new Error(`Missing language catalog: ${tag}`);
    return [
      tag,
      {
        label: entry.label,
        messages,
        ui: (adapterMap[entry.ui] ?? adapters.enUS) as typeof adapters.enUS,
        date: (adapterMap[entry.date] ?? adapters.dateEnUS) as typeof adapters.dateEnUS,
      },
    ];
  }),
);
export type Locale = string;
const fallback = config.fallbackLocale;
const baseCatalog = languages[fallback].messages;
export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && Object.hasOwn(languages, value);
}
/** The configured language closest to the browser's, else the fallback. */
export function browserLocale(): Locale {
  const preferred = typeof navigator === 'undefined' ? [] : navigator.languages;
  for (const requested of preferred) {
    const exact = Object.keys(languages).find(
      (key) => key.toLowerCase() === requested.toLowerCase(),
    );
    if (exact) return exact;
    const match = Object.keys(languages)
      .sort()
      .find((key) => key.split('-')[0].toLowerCase() === requested.split('-')[0].toLowerCase());
    if (isLocale(match)) return match;
  }
  return fallback;
}
// Keep catalogs readable. Escape ICU-reserved literals while retaining named parameters.
function messages(source: Record<string, string>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(source).map(([key, value]) => [
      key,
      value.replace(/\{[A-Za-z]\w*\}|[{}@|]/g, (part) => (part.length > 1 ? part : `{'${part}'}`)),
    ]),
  );
}
export const i18n = createI18n({
  legacy: false,
  locale: browserLocale(),
  fallbackLocale: fallback,
  messages: Object.fromEntries(
    Object.entries(languages).map(([key, language]) => [key, messages(language.messages)]),
  ),
  // Flat message IDs can contain punctuation; do not treat dots as paths.
  messageResolver: (catalog, key) => (catalog as Record<string, string>)[key] ?? null,
  missingWarn: import.meta.env.DEV,
  fallbackWarn: import.meta.env.DEV,
});
export const locale = i18n.global.locale;
export const currentLanguage = computed(
  () => languages[locale.value as Locale] ?? languages[fallback],
);
/** A preference value (`auto` or a tag) as a configured language. */
export function resolveLocale(preference: string): Locale {
  return isLocale(preference) ? preference : browserLocale();
}
export function setLocale(value: string) {
  if (isLocale(value)) locale.value = value;
}
watch(
  locale,
  (value) => {
    if (typeof document !== 'undefined') document.documentElement.lang = value;
  },
  { immediate: true, flush: 'sync' },
);
export function t(key: string, params: Record<string, unknown> = {}): string {
  return i18n.global.t(key, params);
}
/** Resolve explicit system keys only; never look up user-provided text. */
export function translateKey(value: string, fallback = value): string {
  return Object.hasOwn(baseCatalog, value) ? t(value) : fallback;
}
const menuMessages: Record<string, string> = {
  overview: 'overview.title',
  'admin:overview': 'overview.title',
  'admin:rbac': 'navigation.accessControl',
  'rbac-roles': 'navigation.roles',
  'rbac-employees': 'navigation.users',
  'rbac-tenants': 'tenant.title',
  'admin:system': 'navigation.system',
  dictionaries: 'dictionary.title',
  jobs: 'job.title',
  files: 'file.title',
  'operation-logs': 'audit.title',
  notices: 'notice.title',
  settings: 'settings.title',
  'admin:examples': 'navigation.examples',
  assets: 'asset.title',
};
export function menuLabel(node?: {
  key: string;
  route_name?: string | null;
  label: string;
}): string {
  if (!node) return '';
  const customKey = `menu.${node.key.replaceAll(':', '.')}`;
  if (Object.hasOwn(baseCatalog, customKey)) return t(customKey);
  const key = menuMessages[node.route_name || node.key];
  return key ? t(key) : node.label;
}
export function localizedDateTime(value: string | number | Date): string {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return String(value);
  return new Intl.DateTimeFormat(locale.value, {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
  }).format(date);
}

export type Translations = Record<string, string>;
/** Explicit translations only; arbitrary source data is never a catalog lookup. */
export function localizedText(fallback: string, translations?: Translations | null): string {
  if (!translations) return fallback;
  const current = locale.value.toLowerCase();
  const key =
    Object.keys(translations).find((key) => key.toLowerCase() === current) ??
    Object.keys(translations).find((key) => key.toLowerCase() === current.split('-')[0]);
  return (key && translations[key]) || fallback;
}

export function permissionLabel(code: string, fallback: string): string {
  const key = `permission.${code.replaceAll(':', '.')}`;
  return Object.hasOwn(baseCatalog, key) ? t(key) : fallback;
}
