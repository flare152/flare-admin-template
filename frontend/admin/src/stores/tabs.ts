import { defineStore } from 'pinia';
import { computed, nextTick, ref } from 'vue';
import { appConfig } from '@/config';
import { usePreferencesStore } from './preferences';
import { arrange, move, openTab } from '@/utils/tabs';

const SESSION_KEY = appConfig.storagePrefix + '_tabs';
type Saved = { open: string[]; paths: Record<string, string> };

function readSession(): Saved {
  try {
    const saved = JSON.parse(sessionStorage.getItem(SESSION_KEY) ?? '{}') as Partial<Saved>;
    return {
      open: Array.isArray(saved.open) ? saved.open.filter((n) => typeof n === 'string') : [],
      paths: saved.paths && typeof saved.paths === 'object' ? saved.paths : {},
    };
  } catch {
    return { open: [], paths: {} };
  }
}

/**
 * Open page tabs (per browser window) and which pages KeepAlive may keep. Only a tab click
 * restores a kept page; any other navigation to it mounts it again.
 */
export const useTabsStore = defineStore('tabs', () => {
  const preferences = usePreferencesStore();
  const home = appConfig.homeRoute;
  const saved = readSession();
  const open = ref<string[]>(saved.open);
  const paths = ref<Record<string, string>>(saved.paths);
  const pinned = computed(() => preferences.current.pinned_tabs);
  const excluded = ref<string[]>([]);
  const versions = ref<Record<string, number>>({});
  let tabNavigation = false;

  const all = computed(() => arrange(home, pinned.value, open.value, () => true));
  const cachedNames = computed(() =>
    preferences.current.tab_cache ? all.value.filter((n) => !excluded.value.includes(n)) : [],
  );

  function save() {
    try {
      sessionStorage.setItem(SESSION_KEY, JSON.stringify({ open: open.value, paths: paths.value }));
    } catch {
      /* Tabs still work for this page without storage. */
    }
  }
  const names = (allowed: (name: string) => boolean) =>
    arrange(home, pinned.value, open.value, allowed);
  const isFixed = (name: string) => name === home || pinned.value.includes(name);
  const viewKey = (name: string) => `${name}:${versions.value[name] ?? 0}`;

  function visit(name: string, fullPath: string) {
    paths.value = { ...paths.value, [name]: fullPath };
    open.value = openTab(open.value, name, home, pinned.value);
    save();
  }
  function close(closing: readonly string[]) {
    open.value = open.value.filter((n) => !closing.includes(n));
    save();
  }
  function reorder(from: string, to: string) {
    open.value = move(open.value, from, to);
    save();
  }
  /** An unpinned tab goes back to the front of the open tabs. */
  function unpinned(name: string) {
    open.value = [name, ...open.value.filter((n) => n !== name)];
    save();
  }
  function reset() {
    open.value = [];
    paths.value = {};
    excluded.value = [];
    try {
      sessionStorage.removeItem(SESSION_KEY);
    } catch {
      /* Nothing stored. */
    }
  }

  /** The next navigation comes from the tab bar and may restore a kept page. */
  function markTabNavigation() {
    tabNavigation = true;
  }
  /** Before navigating to `name`: drop its kept page unless a tab click asked for it. */
  async function beforeNavigate(name: string) {
    const fromTab = tabNavigation;
    tabNavigation = false;
    if (fromTab || !cachedNames.value.includes(name)) return;
    excluded.value = [...excluded.value, name];
    // KeepAlive prunes in a post-flush watcher; wait for it before the page renders.
    await nextTick();
  }
  /** After the fresh page rendered, let KeepAlive keep it again. */
  function afterNavigate(name: string) {
    if (!excluded.value.includes(name)) return;
    void nextTick(() => (excluded.value = excluded.value.filter((n) => n !== name)));
  }
  /** Mounts the current page again. */
  async function refresh(name: string) {
    excluded.value = [...excluded.value, name];
    await nextTick();
    versions.value = { ...versions.value, [name]: (versions.value[name] ?? 0) + 1 };
    await nextTick();
    excluded.value = excluded.value.filter((n) => n !== name);
  }

  return {
    home,
    paths,
    pinned,
    cachedNames,
    names,
    isFixed,
    viewKey,
    visit,
    close,
    reorder,
    unpinned,
    reset,
    markTabNavigation,
    beforeNavigate,
    afterNavigate,
    refresh,
  };
});
