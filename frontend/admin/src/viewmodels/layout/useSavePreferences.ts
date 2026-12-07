import { useMessage } from 'naive-ui';
import { notifyError } from '@/api/errors';
import { usePreferencesStore } from '@/stores/preferences';
import type { StoredPreferences } from '@/utils/preferences';

/** Applies a preference change at once and reports a failed save; the change stays shown. */
export function useSavePreferences() {
  const preferences = usePreferencesStore();
  const message = useMessage();
  return (patch: StoredPreferences | 'defaults') =>
    (patch === 'defaults' ? preferences.reset() : preferences.update(patch)).catch((e: unknown) =>
      notifyError(e, message.error),
    );
}
