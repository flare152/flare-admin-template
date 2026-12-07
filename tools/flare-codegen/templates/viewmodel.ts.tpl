import { computed, ref } from 'vue';
import { useDialog, useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import { delete@@Entity@@, list@@Entity@@, save@@Entity@@, type @@Entity@@Input, type @@Entity@@Record } from '@/api/@@name@@';
import { useAuthStore } from '@/stores/auth';
import { useRowRefresh } from '@/viewmodels/useRowRefresh';

export type { @@Entity@@Record };

const empty = (): @@Entity@@Input => ({ code: '', name: '', @@js_defaults@@ });

/** The i18n key of the first validation failure, or `null` when the form can be sent. */
export function @@camel@@Invalid(form: @@Entity@@Input): string | null {
  if (!form.code.trim() || !form.name.trim()) return 'record.required';
  return null;
}

export function use@@Resources@@() {
  const auth = useAuthStore(),
    message = useMessage(),
    dialog = useDialog();
  const rows = ref<@@Entity@@Record[]>([]),
    total = ref(0),
    page = ref(1),
    keyword = ref(''),
    loading = ref(false),
    error = ref(''),
    show = ref(false),
    saving = ref(false),
    editing = ref<@@Entity@@Record>(),
    form = ref<@@Entity@@Input>(empty());
  const canCreate = computed(() => auth.can(PERMISSIONS.@@CONST@@_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.@@CONST@@_UPDATE)),
    canDelete = computed(() => auth.can(PERMISSIONS.@@CONST@@_DELETE));
  let request = 0;
  async function load() {
    const current = ++request;
    loading.value = true;
    error.value = '';
    try {
      const result = await list@@Entity@@(page.value, keyword.value);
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
  function edit(row?: @@Entity@@Record) {
    editing.value = row;
    form.value = row ? { code: row.code, name: row.name, @@edit_fields@@ } : empty();
    show.value = true;
  }
  async function save() {
    if (saving.value) return;
    const invalid = @@camel@@Invalid(form.value);
    if (invalid) {
      message.warning(t(invalid));
      return;
    }
    saving.value = true;
    try {
      const saved = await save@@Entity@@(form.value, editing.value);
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
  function remove(row: @@Entity@@Record) {
    dialog.warning({
      title: t('record.deleteTitle'),
      content: t('common.deleteNamed', { name: row.name }),
      positiveText: t('common.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await delete@@Entity@@(row);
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
