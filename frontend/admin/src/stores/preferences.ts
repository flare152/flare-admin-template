import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { savePreferences } from '@/api/admin';
import { appConfig } from '@/config';
import { effective, prune, sanitize, type StoredPreferences } from '@/utils/preferences';

const LOCAL_KEY = appConfig.storagePrefix + '_preferences';

function readLocal(): StoredPreferences {
  try {
    return sanitize(JSON.parse(localStorage.getItem(LOCAL_KEY) ?? '{}'));
  } catch {
    return {};
  }
}
function writeLocal(value: StoredPreferences) {
  try {
    localStorage.setItem(LOCAL_KEY, JSON.stringify(value));
  } catch {
    /* Preferences still apply for this page without storage. */
  }
}

/**
 * The account's preferences over the deployment defaults. A local copy paints the first screen;
 * the server copy from `/me` replaces it after sign-in, and changes are saved to the account.
 */
export const usePreferencesStore = defineStore('preferences', () => {
  const stored = ref<StoredPreferences>(readLocal());
  const current = computed(() => effective(appConfig.preferenceDefaults, stored.value));
  const query =
    typeof window !== 'undefined' && window.matchMedia
      ? window.matchMedia('(prefers-color-scheme: dark)')
      : null;
  const systemDark = ref(!!query?.matches);
  query?.addEventListener?.('change', (event) => (systemDark.value = event.matches));
  const isDark = computed(
    () => current.value.theme === 'dark' || (current.value.theme === 'system' && systemDark.value),
  );
  // Before sign-in (the login page) changes stay in this browser only.
  let signedIn = false;
  let saving: Promise<void> | null = null;
  let dirty = false;

  function hydrate(raw: unknown) {
    signedIn = true;
    stored.value = sanitize(raw);
    writeLocal(stored.value);
  }
  function signOut() {
    signedIn = false;
  }
  /** One request at a time; changes made meanwhile go out once it finishes. */
  function persist(): Promise<void> {
    if (saving) {
      dirty = true;
      return saving;
    }
    saving = (async () => {
      try {
        do {
          dirty = false;
          await savePreferences(stored.value);
        } while (dirty);
      } finally {
        saving = null;
      }
    })();
    return saving;
  }
  function replace(next: StoredPreferences): Promise<void> {
    stored.value = prune(appConfig.preferenceDefaults, sanitize(next));
    writeLocal(stored.value);
    return signedIn ? persist() : Promise.resolve();
  }
  /** Applies at once and saves; a failed save keeps what is shown and rejects for the caller. */
  const update = (patch: StoredPreferences) => replace({ ...stored.value, ...patch });
  const reset = () => replace({});

  return { stored, current, isDark, hydrate, signOut, update, reset };
});
