import { t, locale } from '@/i18n';
import { ref, watch, toValue, onScopeDispose, type MaybeRefOrGetter } from 'vue';
import { systemGet } from '@/api/system';
import { useAuthStore } from '@/stores/auth';
export interface DictionaryOption {
  label: string;
  value: string;
}
/** Per-instance state: no dictionary data is shared across sessions or tenants. */
export function useDictionary(code: MaybeRefOrGetter<string>) {
  const auth = useAuthStore();
  const options = ref<DictionaryOption[]>([]),
    loading = ref(false),
    error = ref('');
  let sequence = 0;
  async function reload() {
    const current = ++sequence;
    options.value = [];
    error.value = '';
    loading.value = false;
    const key = toValue(code);
    if (!key || !auth.token || !auth.tenantId) return;
    loading.value = true;
    try {
      const rows = await systemGet<DictionaryOption[]>(
        '/dictionary-options/' + encodeURIComponent(key),
      );
      if (current === sequence) options.value = rows;
    } catch (e) {
      if (current === sequence)
        error.value = e instanceof Error ? e.message : t('请求失败，请重试');
    } finally {
      if (current === sequence) loading.value = false;
    }
  }
  watch([() => toValue(code), () => auth.tenantId, () => auth.token, () => locale.value], reload, {
    immediate: true,
    flush: 'sync',
  });
  onScopeDispose(() => {
    sequence++;
  });
  const labelOf = (value: string) =>
    options.value.find((option) => option.value === value)?.label ?? value;
  return { options, loading, error, reload, labelOf };
}
