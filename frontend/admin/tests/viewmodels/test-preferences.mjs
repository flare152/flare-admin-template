import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from '../support/load.mjs';

const prefs = load('@/utils/preferences');
const { preferenceDefaults: defaults } = load('@/config').appConfig;

test("defaults: today's behaviour until someone opts in", () => {
  assert.deepEqual(
    [defaults.tab_cache, defaults.row_refresh, defaults.layout, defaults.theme],
    [false, 'table', 'side', 'light'],
  );
});

test('sanitize keeps well-formed known keys and drops the rest', () => {
  assert.deepEqual(
    prefs.sanitize({
      theme: 'sepia',
      layout: 'mix',
      primary_color: '#315DE5',
      tab_cache: 'yes',
      show_tabs: false,
      locale: 'zh-CN',
      pinned_tabs: ['jobs', 'jobs', 'Bad', 3, 'files'],
      font: 'serif',
    }),
    { layout: 'mix', show_tabs: false, locale: 'zh-CN', pinned_tabs: ['jobs', 'files'] },
  );
  for (const bad of [null, 'x', [], 42]) assert.deepEqual(prefs.sanitize(bad), {});
  const many = Array.from({ length: 20 }, (_, i) => `r${i}`);
  assert.equal(prefs.sanitize({ pinned_tabs: many }).pinned_tabs.length, prefs.MAX_PINNED_TABS);
});

test('prune drops values equal to the default; effective merges over defaults', () => {
  const stored = prefs.prune(defaults, { theme: 'light', tab_cache: true, pinned_tabs: [] });
  assert.deepEqual(stored, { tab_cache: true });
  const current = prefs.effective(defaults, stored);
  assert.equal(current.tab_cache, true);
  assert.equal(current.row_refresh, 'table');
});

test('shade mixes toward white or black', () => {
  assert.equal(prefs.shade('#315de5', 0), '#315de5');
  assert.equal(prefs.shade('#315de5', 1), '#ffffff');
  assert.equal(prefs.shade('#315de5', -1), '#000000');
  assert.equal(prefs.shade('#000000', 0.5), '#808080');
});

test('preferences store: applies at once, saves once at a time, keeps the value on failure', async () => {
  const sent = [];
  let fail = false;
  const { createPinia, setActivePinia } = load('pinia');
  setActivePinia(createPinia());
  const { usePreferencesStore } = load('@/stores/preferences', {
    '@/api/admin': {
      savePreferences: async (body) => {
        sent.push(JSON.parse(JSON.stringify(body)));
        await Promise.resolve();
        if (fail) throw new Error('offline');
        return body;
      },
    },
  });
  const store = usePreferencesStore();
  await store.update({ theme: 'dark' });
  assert.deepEqual(sent, [], 'before sign-in changes stay local');
  store.hydrate({ theme: 'sepia', tab_cache: true });
  assert.deepEqual(store.stored, { tab_cache: true });
  assert.equal(store.current.theme, 'light');
  const first = store.update({ theme: 'dark' });
  const second = store.update({ layout: 'top' });
  await Promise.all([first, second]);
  assert.deepEqual(sent, [
    { tab_cache: true, theme: 'dark' },
    { tab_cache: true, theme: 'dark', layout: 'top' },
  ]);
  assert.equal(store.isDark, true);
  fail = true;
  await assert.rejects(store.update({ row_refresh: 'row' }), /offline/);
  assert.equal(store.current.row_refresh, 'row', 'a failed save keeps what is shown');
  fail = false;
  await store.reset();
  assert.deepEqual(sent.at(-1), {});
  assert.equal(store.current.theme, 'light');
});
