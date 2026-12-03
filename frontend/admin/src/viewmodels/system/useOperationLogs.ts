import { ref } from 'vue';
import { errorMessage } from '@/api/errors';
import { systemGet, type OperationLog, type Page } from '@/api/system';

export type { OperationLog };

export function useOperationLogs() {
  const rows = ref<OperationLog[]>([]),
    total = ref(0),
    page = ref(1),
    keyword = ref(''),
    busy = ref(false),
    error = ref('');
  async function load() {
    busy.value = true;
    error.value = '';
    try {
      const p = await systemGet<Page<OperationLog>>('/operation-logs', {
        page: page.value,
        keyword: keyword.value,
      });
      rows.value = p.items;
      total.value = p.total;
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      busy.value = false;
    }
  }
  return { rows, total, page, keyword, busy, error, load };
}
