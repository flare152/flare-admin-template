import { computed, ref } from 'vue';
import { useDialog, useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import { deleteAsset, listAsset, saveAsset, type AssetInput, type AssetRecord } from '@/api/asset';
import { useAuthStore } from '@/stores/auth';
import { useRowRefresh } from '@/viewmodels/useRowRefresh';

export type { AssetRecord };

const empty = (): AssetInput => ({
  code: '',
  name: '',
  location: '',
  custodian: '',
  description: '',
  quantity: 1,
  is_active: true,
});
export const assetStatusCode = (active: boolean) => (active ? 'enabled' : 'disabled');

/** The i18n key of the first validation failure, or `null` when the form can be sent. */
export function assetInvalid(form: AssetInput, status: unknown): string | null {
  if (!form.code.trim() || !form.name.trim()) return 'asset.required';
  if (form.quantity < 0) return 'asset.quantityInvalid';
  if (status !== 'enabled' && status !== 'disabled') return 'asset.statusInvalid';
  return null;
}

export function useAssets() {
  const auth = useAuthStore(),
    message = useMessage(),
    dialog = useDialog();
  const rows = ref<AssetRecord[]>([]),
    total = ref(0),
    page = ref(1),
    keyword = ref(''),
    loading = ref(false),
    error = ref(''),
    show = ref(false),
    saving = ref(false),
    editing = ref<AssetRecord>(),
    form = ref<AssetInput>(empty()),
    status = ref<string | string[] | null>('enabled');
  const canCreate = computed(() => auth.can(PERMISSIONS.ADMIN_ASSETS_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_ASSETS_UPDATE)),
    canDelete = computed(() => auth.can(PERMISSIONS.ADMIN_ASSETS_DELETE));
  const statusOptions = computed(() => [
    { label: t('common.enabled'), value: 'enabled' },
    { label: t('common.disabled'), value: 'disabled' },
  ]);
  const statusLabel = (value: string) =>
    statusOptions.value.find((option) => option.value === value)?.label ?? value;
  let request = 0;
  async function load() {
    const current = ++request;
    loading.value = true;
    error.value = '';
    try {
      const result = await listAsset(page.value, keyword.value);
      if (current === request) {
        rows.value = result.items;
        total.value = result.total;
      }
    } catch (e) {
      if (current === request) error.value = errorMessage(e);
    } finally {
      if (current === request) loading.value = false;
    }
  }
  // Saving returns the row, so a row refresh needs no extra read.
  const { refreshRow } = useRowRefresh({ rows, reload: load });
  function search() {
    page.value = 1;
    void load();
  }
  function edit(row?: AssetRecord) {
    editing.value = row;
    form.value = row
      ? {
          code: row.code,
          name: row.name,
          location: row.location,
          custodian: row.custodian,
          description: row.description,
          quantity: row.quantity,
          is_active: row.is_active,
        }
      : empty();
    status.value = assetStatusCode(form.value.is_active);
    show.value = true;
  }
  async function save() {
    if (saving.value) return;
    const invalid = assetInvalid(form.value, status.value);
    if (invalid) {
      message.warning(t(invalid));
      return;
    }
    form.value.is_active = status.value === 'enabled';
    saving.value = true;
    try {
      const saved = await saveAsset(form.value, editing.value);
      show.value = false;
      message.success(t('common.savedSuccess'));
      if (editing.value) await refreshRow(editing.value.id, saved);
      else await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  function remove(row: AssetRecord) {
    dialog.warning({
      title: t('asset.deleteTitle'),
      content: t('common.deleteNamed', { name: row.name }),
      positiveText: t('common.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await deleteAsset(row);
          if (rows.value.length === 1 && page.value > 1) page.value--;
          await load();
          message.success(t('common.deleted'));
        } catch (e) {
          notifyError(e, message.error);
          return false;
        }
      },
    });
  }
  return {
    rows,
    total,
    page,
    keyword,
    loading,
    error,
    show,
    saving,
    editing,
    form,
    status,
    statusOptions,
    statusLabel,
    canCreate,
    canUpdate,
    canDelete,
    load,
    search,
    edit,
    save,
    remove,
  };
}
