import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { permissionLabel, t } from '@/i18n';
import { notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import {
  createRole,
  deleteRole,
  getRole,
  getRolePermissions,
  grantRolePermissions,
  listPermissionCatalog,
  listRoles,
  updateRole,
  type IamRole,
} from '@/api/iam';
import { useAuthStore } from '@/stores/auth';
import { useAuditReason } from '@/viewmodels/useAuditReason';
import { useRowRefresh } from '@/viewmodels/useRowRefresh';

export type { IamRole };

/** Roles whose name and code contain the (case-insensitive) keywords. */
export function filterRoles(roles: IamRole[], name: string, code: string) {
  const nameKw = name.trim().toLowerCase();
  const codeKw = code.trim().toLowerCase();
  return roles.filter((x) => {
    if (nameKw && !x.name.toLowerCase().includes(nameKw)) return false;
    if (codeKw && !x.code.toLowerCase().includes(codeKw)) return false;
    return true;
  });
}

export function useRoles() {
  const message = useMessage();
  const auth = useAuthStore();
  const confirmWithReason = useAuditReason();
  const loading = ref(false);
  const roles = ref<IamRole[]>([]);
  const nameKeyword = ref('');
  const codeKeyword = ref('');
  const page = ref(1);
  const pageSize = ref(10);
  const showRoleModal = ref(false);
  const editingRoleId = ref('');
  const roleForm = ref({ code: '', name: '', description: '' });
  const showPermModal = ref(false);
  const activeRoleId = ref('');
  const selectedPermCodes = ref<string[]>([]);
  const permissionOptions = ref<{ label: string; value: string }[]>([]);
  const canCreate = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_ROLES_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_ROLES_UPDATE)),
    canAssign = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_ROLES_ASSIGN)),
    canDelete = computed(() => auth.can(PERMISSIONS.ADMIN_RBAC_ROLES_DELETE));

  const filteredRoles = computed(() =>
    filterRoles(roles.value, nameKeyword.value, codeKeyword.value),
  );
  const pagedRoles = computed(() => {
    const start = (page.value - 1) * pageSize.value;
    return filteredRoles.value.slice(start, start + pageSize.value);
  });
  function onPageSize(n: number) {
    pageSize.value = n;
    page.value = 1;
  }
  function resetSearch() {
    nameKeyword.value = '';
    codeKeyword.value = '';
    page.value = 1;
  }
  async function reloadRoles() {
    page.value = 1;
    loading.value = true;
    try {
      roles.value = await listRoles();
    } catch (e: unknown) {
      notifyError(e, message.error);
    } finally {
      loading.value = false;
    }
  }
  const { refreshRow } = useRowRefresh({ rows: roles, reload: reloadRoles, fetchOne: getRole });
  function openCreate() {
    editingRoleId.value = '';
    roleForm.value = { code: '', name: '', description: '' };
    showRoleModal.value = true;
  }
  function openEdit(row: IamRole) {
    editingRoleId.value = row.id;
    roleForm.value = { code: row.code, name: row.name, description: row.description || '' };
    showRoleModal.value = true;
  }
  async function submitRole() {
    const payload = {
      code: roleForm.value.code.trim(),
      name: roleForm.value.name.trim(),
      description: roleForm.value.description.trim() || null,
    };
    if (!payload.code || !payload.name) {
      message.warning(t('role.required'));
      return;
    }
    try {
      const id = editingRoleId.value;
      if (id) {
        const updated = await updateRole(id, payload);
        message.success(t('role.updated'));
        showRoleModal.value = false;
        await refreshRow(id, updated ?? undefined);
        return;
      }
      await createRole(payload);
      message.success(t('role.created'));
      showRoleModal.value = false;
      await reloadRoles();
    } catch (e: unknown) {
      notifyError(e, message.error);
    }
  }
  async function openPermAssign(row: IamRole) {
    activeRoleId.value = row.id;
    showPermModal.value = true;
    try {
      const [catalog, selected] = await Promise.all([
        listPermissionCatalog(),
        getRolePermissions(row.id),
      ]);
      permissionOptions.value = catalog.map((p) => ({
        label: `${permissionLabel(p.code, p.code)} (${p.code})`,
        value: p.code,
      }));
      selectedPermCodes.value = selected;
    } catch (e: unknown) {
      notifyError(e, message.error);
    }
  }
  async function submitRolePerms() {
    if (!activeRoleId.value) return;
    try {
      await grantRolePermissions(activeRoleId.value, selectedPermCodes.value);
      message.success(t('role.assignmentsSaved'));
      showPermModal.value = false;
      await refreshRow(activeRoleId.value);
    } catch (e: unknown) {
      notifyError(e, message.error);
    }
  }
  function doDelete(row: IamRole) {
    confirmWithReason(
      t('permission.deleteTitle'),
      t('permission.deleteConfirmation', { name: row.name }),
      async (reason) => {
        await deleteRole(row.id, reason);
        message.success(t('role.deleted'));
        await reloadRoles();
      },
    );
  }
  return {
    loading,
    nameKeyword,
    codeKeyword,
    page,
    pageSize,
    showRoleModal,
    editingRoleId,
    roleForm,
    showPermModal,
    activeRoleId,
    selectedPermCodes,
    permissionOptions,
    canCreate,
    canUpdate,
    canAssign,
    canDelete,
    filteredRoles,
    pagedRoles,
    onPageSize,
    resetSearch,
    reloadRoles,
    openCreate,
    openEdit,
    submitRole,
    openPermAssign,
    submitRolePerms,
    doDelete,
  };
}
