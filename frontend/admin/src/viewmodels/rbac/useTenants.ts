import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import { createTenant, getTenant, listTenants, updateTenant, type IamTenant } from '@/api/iam';
import { useRowRefresh } from '@/viewmodels/useRowRefresh';
import { useAuthStore } from '@/stores/auth';

export type { IamTenant };
export const TENANT_PAGE_SIZE = 20;

/** The catalog list has no total; one extra page stays reachable while a page is full. */
export const tenantItemCount = (page: number, rowCount: number) =>
  (page - 1) * TENANT_PAGE_SIZE + rowCount + (rowCount === TENANT_PAGE_SIZE ? 1 : 0);

const blank = () => ({
  code: '',
  name: '',
  is_active: true,
  username: '',
  password: '',
  display_name: '',
  email: '',
});

export function useTenants() {
  const message = useMessage(),
    auth = useAuthStore(),
    rows = ref<IamTenant[]>([]),
    keyword = ref(''),
    page = ref(1),
    loading = ref(false),
    saving = ref(false),
    show = ref(false),
    editing = ref<IamTenant | null>(null),
    error = ref(''),
    form = ref(blank());
  const canCreate = computed(() => auth.can(PERMISSIONS.CATALOG_TENANTS_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.CATALOG_TENANTS_UPDATE));
  /** One key per create form: a retried submission is deduplicated by the server. */
  let idempotencyKey = '';
  const itemCount = computed(() => tenantItemCount(page.value, rows.value.length));
  const { refreshRow } = useRowRefresh({
    rows,
    reload: () => load(),
    fetchOne: getTenant,
    key: (row) => row.tenant_id,
  });
  async function load() {
    loading.value = true;
    error.value = '';
    try {
      rows.value = await listTenants({
        keyword: keyword.value.trim() || undefined,
        limit: TENANT_PAGE_SIZE,
        offset: (page.value - 1) * TENANT_PAGE_SIZE,
      });
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }
  function search() {
    page.value = 1;
    void load();
  }
  function edit(row?: IamTenant) {
    editing.value = row || null;
    form.value = row
      ? { ...blank(), code: row.code, name: row.name, is_active: row.is_active }
      : blank();
    idempotencyKey = row ? '' : crypto.randomUUID();
    show.value = true;
  }
  async function save() {
    const f = form.value;
    saving.value = true;
    try {
      if (editing.value) {
        const id = editing.value.tenant_id;
        const updated = await updateTenant(id, {
          revision: editing.value.revision,
          name: f.name.trim(),
          is_active: f.is_active,
        });
        show.value = false;
        message.success(t('tenant.saved'));
        await refreshRow(id, updated ?? undefined);
        return;
      } else {
        if (!f.username.trim() || f.password.length < 12) {
          message.warning(t('tenant.adminRequired'));
          return;
        }
        await createTenant(
          {
            code: f.code.trim(),
            name: f.name.trim(),
            owner: {
              username: f.username.trim(),
              password: f.password,
              display_name: f.display_name.trim() || t('tenant.administrator'),
              email: f.email.trim() || null,
            },
          },
          idempotencyKey,
        );
      }
      show.value = false;
      message.success(t('tenant.saved'));
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  return {
    rows,
    keyword,
    page,
    loading,
    saving,
    show,
    editing,
    error,
    form,
    canCreate,
    canUpdate,
    itemCount,
    load,
    search,
    edit,
    save,
  };
}
