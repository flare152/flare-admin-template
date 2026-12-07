import { api, authStore, errors, i18n, load, naive } from './load.mjs';

/**
 * Loads view model `id` with fake feedback, i18n, errors, auth (granting `codes`) and preferences
 * (`preferences` overrides the effective values), plus fake API modules: `apis` maps a module id
 * to the answers of its functions.
 */
export function setup(
  id,
  { codes = [], auth: fields = {}, preferences = {}, apis = {}, fakes = {} } = {},
) {
  const feedback = naive();
  const auth = authStore(codes, fields);
  const calls = {};
  const modules = {};
  for (const [name, answers] of Object.entries(apis)) {
    const fake = api(answers);
    calls[name] = fake.calls;
    modules[name] = fake.module;
  }
  const exports = load(id, {
    'naive-ui': feedback.module,
    '@/i18n': i18n,
    '@/api/errors': errors,
    '@/stores/auth': { useAuthStore: () => auth },
    '@/stores/preferences': {
      usePreferencesStore: () => ({ current: { row_refresh: 'table', ...preferences } }),
    },
    ...modules,
    ...fakes,
  });
  return { exports, auth, calls, messages: feedback.messages, dialogs: feedback.dialogs };
}
