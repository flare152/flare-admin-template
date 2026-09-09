import { computed, watch } from 'vue';
import { createI18n } from 'vue-i18n';
import { zhCN, enUS, dateZhCN, dateEnUS } from 'naive-ui';
import { appConfig } from '@/config';
import zh from './locales/zh-CN.json';
import en from './locales/en-US.json';

// Register each language here, including its component-library and date locale.
export const languages = {
  'zh-CN': { label: '简体中文', messages: zh, ui: zhCN, date: dateZhCN },
  'en-US': { label: 'English', messages: en, ui: enUS, date: dateEnUS },
} as const;
export type Locale = keyof typeof languages;
const storageKey = `${appConfig.storagePrefix}_locale`;
export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && Object.hasOwn(languages, value);
}
function initialLocale(): Locale {
  try {
    const saved = localStorage.getItem(storageKey);
    if (isLocale(saved)) return saved;
  } catch {
    /* Storage may be unavailable in private or restricted contexts. */
  }
  const preferred = typeof navigator === 'undefined' ? [] : navigator.languages;
  for (const requested of preferred) {
    if (isLocale(requested)) return requested;
    const match = Object.keys(languages).find(
      (key) => key.split('-')[0] === requested.split('-')[0],
    );
    if (isLocale(match)) return match;
  }
  return 'zh-CN';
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
  locale: initialLocale(),
  fallbackLocale: 'zh-CN',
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
  () => languages[locale.value as Locale] ?? languages['zh-CN'],
);
export function setLocale(value: string) {
  if (isLocale(value)) locale.value = value;
}
watch(
  locale,
  (value) => {
    if (typeof document !== 'undefined') document.documentElement.lang = value;
    try {
      localStorage.setItem(storageKey, value);
    } catch {
      /* Switching still works without storage. */
    }
  },
  { immediate: true, flush: 'sync' },
);
export function t(key: string, params: Record<string, unknown> = {}): string {
  return i18n.global.t(key, params);
}
/** Translate only known system text; never rewrite arbitrary user content. */
export function systemText(value: string): string {
  return Object.hasOwn(zh, value) ? t(value) : value;
}
const generatedMenus = import.meta.glob<{
  code: string;
  name: string;
  translations: Record<string, string>;
}>('./modules/*.json', { eager: true, import: 'default' });
const menuMessages: Record<string, string> = {
  overview: '工作概览',
  'admin:overview': '工作概览',
  'admin:rbac': '权限管理',
  'rbac-roles': '角色管理',
  'rbac-employees': '用户管理',
  'rbac-permissions': '权限管理菜单',
  'rbac-tenants': '租户管理',
  'admin:system': '系统管理',
  dictionaries: '数据字典',
  jobs: '定时任务',
  files: '文件管理',
  'operation-logs': '操作日志',
  settings: '系统配置',
  'admin:examples': '业务示例',
  assets: '资产管理',
};
export function menuLabel(node?: {
  key: string;
  route_name?: string | null;
  label: string;
}): string {
  if (!node) return '';
  const generated = Object.values(generatedMenus).find((item) => item.code === node.key);
  if (generated) return localizedText(generated.name, generated.translations);
  const customKey = `menu.${node.key}`;
  if (Object.hasOwn(zh, customKey)) return t(customKey);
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
  const key = `permission.${code}`;
  return Object.hasOwn(zh, key) ? t(key) : fallback;
}
