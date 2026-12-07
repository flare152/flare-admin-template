import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import {
  createEmployee,
  deleteEmployee,
  getEmployee,
  listEmployees,
  listTenants,
  resetEmployeeMfa,
  setEmployeePassword,
  updateEmployee,
  type IamEmployee,
} from '@/api/iam';
import { useAuthStore } from '@/stores/auth';
import { useAuditReason } from '@/viewmodels/useAuditReason';
import { useRowRefresh } from '@/viewmodels/useRowRefresh';
import { useIamRoleBinding } from './useIamRoleBinding';

export type { IamEmployee };

export const employeeLabel = (row: IamEmployee) => (row.display_name ?? '').trim() || row.username;
/** The list has no total; one extra page stays reachable while a page is full. */
export const employeeItemCount = (offset: number, rowCount: number, pageSize: number) =>
  rowCount < pageSize ? offset + rowCount : offset + rowCount + 1;

const blank = () => ({
  username: '',
  password: '',
  display_name: '',
  avatar: '',
  phone: '',
  email: '',
  is_active: true,
});

export function useEmployees() {
  const message = useMessage();
  const auth = useAuthStore();
  const confirmWithReason = useAuditReason();
  /** Platform staff may target one tenant; empty means the platform scope. */
  const selectedTenant = ref('');
  const tenantOptions = ref<{ label: string; value: string }[]>([]);
  const tenant = () => selectedTenant.value || undefined;
  const showTenantPicker = computed(() => !auth.tenantId && tenantOptions.value.length > 0);
  const roleBinding = useIamRoleBinding(() => selectedTenant.value);
  const canCreate = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_EMPLOYEES_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_EMPLOYEES_UPDATE)),
    canSetPassword = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_EMPLOYEES_PASSWORD)),
    canDelete = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_EMPLOYEES_DELETE));
  /** Tenant scoping is for platform staff and needs the tenant catalog. */
  const canPickTenant = computed(
    () => !auth.tenantId && auth.can(PERMISSIONS.CATALOG_TENANTS_READ),
  );

  const loading = ref(false);
  const rows = ref<IamEmployee[]>([]);
  const page = ref(1);
  const pageSize = ref(12);
  const itemCount = ref(0);
  const keyword = ref('');
  const showModal = ref(false);
  const editingId = ref('');
  const form = ref(blank());
  const showPwdModal = ref(false);
  const pwdSubmitting = ref(false);
  const pwdTitle = ref(t('login.password'));
  const pwdSubject = ref<IamEmployee | null>(null);
  const pwdForm = ref({ password: '' });
  const { refreshRow } = useRowRefresh({
    rows,
    reload: () => reload(),
    fetchOne: (id) => getEmployee(id, tenant()),
  });

  function openPwdModal(row: IamEmployee) {
    pwdSubject.value = row;
    pwdTitle.value = t('user.passwordTitle', { p0: employeeLabel(row) });
    pwdForm.value = { password: '' };
    showPwdModal.value = true;
  }
  async function submitPwdModal() {
    const row = pwdSubject.value;
    const password = pwdForm.value.password;
    if (!row) return;
    if (password.length < 12) {
      message.warning(t('user.passwordLength'));
      return;
    }
    pwdSubmitting.value = true;
    try {
      await setEmployeePassword(row.id, password, tenant());
      message.success(t('user.passwordUpdated'));
      showPwdModal.value = false;
      await refreshRow(row.id);
    } catch (e: unknown) {
      notifyError(e, message.error);
    } finally {
      pwdSubmitting.value = false;
    }
  }
  function confirmDeleteEmployee(row: IamEmployee) {
    confirmWithReason(t('common.delete'), t('user.deleteConfirmation'), async (reason) => {
      await deleteEmployee(row.id, reason, tenant());
      message.success(t('common.deleted'));
      await reload();
    });
  }
  function confirmResetMfa(row: IamEmployee) {
    confirmWithReason(
      t('user.resetMfa'),
      t('user.resetMfaConfirmation', { name: employeeLabel(row) }),
      async (reason) => {
        await resetEmployeeMfa(row.id, reason, tenant());
        message.success(t('user.mfaReset'));
        await refreshRow(row.id);
      },
    );
  }
  async function reload() {
    loading.value = true;
    try {
      const offset = (page.value - 1) * pageSize.value;
      const data = await listEmployees(
        { limit: pageSize.value, offset, keyword: keyword.value.trim() || undefined },
        tenant(),
      );
      rows.value = data;
      itemCount.value = employeeItemCount(offset, data.length, pageSize.value);
    } catch (e: unknown) {
      notifyError(e, message.error);
    } finally {
      loading.value = false;
    }
  }
  function searchEmployees() {
    page.value = 1;
    void reload();
  }
  function resetSearch() {
    keyword.value = '';
    searchEmployees();
  }
  function onPageSize(n: number) {
    pageSize.value = n;
    searchEmployees();
  }
  function openCreate() {
    editingId.value = '';
    form.value = blank();
    showModal.value = true;
  }
  function openEdit(row: IamEmployee) {
    editingId.value = row.id;
    form.value = {
      username: row.username,
      password: '',
      display_name: row.display_name,
      avatar: row.avatar ?? '',
      phone: row.phone ?? '',
      email: row.email ?? '',
      is_active: row.is_active,
    };
    showModal.value = true;
  }
  async function submitModal() {
    const f = form.value;
    const u = f.username.trim();
    const display_name = f.display_name.trim() || u;
    const optional = (v: string) => v.trim() || null;
    try {
      if (editingId.value) {
        const id = editingId.value;
        const updated = await updateEmployee(
          editingId.value,
          {
            display_name,
            is_active: f.is_active,
            avatar: optional(f.avatar),
            phone: optional(f.phone),
            email: optional(f.email),
          },
          tenant(),
        );
        message.success(t('common.saved'));
        showModal.value = false;
        await refreshRow(id, updated ?? undefined);
        return;
      } else {
        if (!u || f.password.length < 12) {
          message.warning(t('user.credentialsRequired'));
          return;
        }
        await createEmployee(
          {
            username: u,
            password: f.password,
            display_name,
            avatar: optional(f.avatar),
            phone: optional(f.phone),
            email: optional(f.email),
          },
          tenant(),
        );
        message.success(t('user.created'));
      }
      showModal.value = false;
      await reload();
    } catch (e: unknown) {
      notifyError(e, message.error);
    }
  }
  async function start() {
    if (canPickTenant.value) {
      try {
        const tenants = await listTenants({ limit: 100 });
        tenantOptions.value = [
          { label: t('user.platformScope'), value: '' },
          ...tenants.map((x) => ({ label: `${x.name} (${x.code})`, value: x.tenant_id })),
        ];
      } catch (e) {
        notifyError(e, message.error);
      }
    }
    await reload();
  }
  return {
    ...roleBinding,
    selectedTenant,
    tenantOptions,
    showTenantPicker,
    canCreate,
    canUpdate,
    canSetPassword,
    canDelete,
    loading,
    rows,
    page,
    pageSize,
    itemCount,
    keyword,
    showModal,
    editingId,
    form,
    showPwdModal,
    pwdSubmitting,
    pwdTitle,
    pwdForm,
    openPwdModal,
    submitPwdModal,
    confirmDeleteEmployee,
    confirmResetMfa,
    reload,
    searchEmployees,
    resetSearch,
    onPageSize,
    openCreate,
    openEdit,
    submitModal,
    start,
  };
}
