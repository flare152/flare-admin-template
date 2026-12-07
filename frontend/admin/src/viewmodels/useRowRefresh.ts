import type { Ref } from 'vue';
import { normalizeError } from '@/api/errors';
import { usePreferencesStore } from '@/stores/preferences';

type RowRefreshOptions<T> = {
  rows: Ref<T[]>;
  /** Reloads the current page of the list. */
  reload: () => Promise<unknown>;
  /** Reads one row again; lists without a single-row read always reload. */
  fetchOne?: (id: string) => Promise<T>;
  key?: (row: T) => string;
};

/**
 * After a row action: with the `row` preference, read that row again and replace it in place (a
 * row that no longer exists leaves the list); otherwise reload the page. Creating or deleting
 * changes counts and pages, so those callers reload.
 */
export function useRowRefresh<T>({
  rows,
  reload,
  fetchOne,
  key = (row) => String((row as { id: unknown }).id),
}: RowRefreshOptions<T>) {
  const preferences = usePreferencesStore();
  const rowMode = () => preferences.current.row_refresh === 'row';
  function replace(id: string, record: T | null) {
    const at = rows.value.findIndex((row) => key(row) === id);
    if (at < 0) return;
    const next = [...rows.value];
    if (record) next.splice(at, 1, record);
    else next.splice(at, 1);
    rows.value = next;
  }
  /** `record`: the row the action already returned, which saves the extra read. */
  async function refreshRow(id: string, record?: T): Promise<void> {
    if (!rowMode()) return void (await reload());
    if (record) return replace(id, record);
    if (!fetchOne) return void (await reload());
    try {
      replace(id, await fetchOne(id));
    } catch (e: unknown) {
      if (normalizeError(e).status === 404) replace(id, null);
      else await reload();
    }
  }
  return { refreshRow };
}
