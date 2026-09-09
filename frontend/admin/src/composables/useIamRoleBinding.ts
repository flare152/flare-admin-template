import { t } from '@/i18n';
import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { useAuthStore } from '@/stores/auth';
import {
  assignEmployeeRole,
  listEmployeeRoles,
  listRoles,
  removeEmployeeRole,
} from '@/modules/iam/api';
import type { IamRole } from '@/modules/iam/api/types';

/** 与 `iam_http_route_policies`、权限分配页一致：有 view 即可打开弹窗，有 manage 才可提交 */
export const RBAC_ASSIGNMENT_VIEW = 'admin:rbac:assignments';
export const RBAC_ASSIGNMENT_MANAGE = 'admin:rbac:assignments:manage';

/** 用户管理行内「角色分配」：租户内可操作，不依赖整页「权限分配」权限 */
export const RBAC_EMPLOYEES_ASSIGN_ROLES = 'admin:rbac:employees:assign_roles';
export const RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE = 'admin:rbac:employees:assign_roles:manage';

/** 租户内可绑定 IAM 角色的主体；`id` 须为 `iam_employees.id`（与 JWT `sub` / `iam_user_roles.user_sub` 一致）。 */
export type IamRoleBindingSubject = {
  id: string;
  username: string;
  /** 弹窗标题展示名 */
  label: string;
};

function roleIdsFromApi(roles: IamRole[]): string[] {
  return roles.map((r) => r.id);
}

function errText(e: unknown, fallback: string): string {
  return e instanceof Error ? e.message : fallback;
}

/**
 * 租户内「主体 ↔ 角色」绑定：调用 `rbac/employees/{id}/roles` 系列接口，写入 `iam_user_roles`。
 * 管理员工账号的角色绑定。
 */
export function useIamRoleBinding(resolveTenant?: () => string) {
  const auth = useAuthStore();
  const message = useMessage();

  const canOpenRolesModal = computed(() => {
    const c = auth.permissionCodes;
    return (
      c.includes(RBAC_ASSIGNMENT_VIEW) ||
      c.includes(RBAC_ASSIGNMENT_MANAGE) ||
      c.includes(RBAC_EMPLOYEES_ASSIGN_ROLES) ||
      c.includes(RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE)
    );
  });

  const canSaveRoleBinding = computed(
    () =>
      auth.permissionCodes.includes(RBAC_ASSIGNMENT_MANAGE) ||
      auth.permissionCodes.includes(RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE),
  );

  const showRoles = ref(false);
  const roleBindingSubject = ref<IamRoleBindingSubject | null>(null);
  const rolesLoading = ref(false);
  const rolesSaving = ref(false);
  const roleSelectOptions = ref<{ label: string; value: string }[]>([]);
  const selectedRoleIds = ref<string[]>([]);
  const baselineRoleIds = ref<string[]>([]);

  const rolesModalTitle = computed(() => {
    const u = roleBindingSubject.value?.label ?? '';
    return u ? t('role.assignmentTitle', { p0: u }) : t('role.assignment');
  });

  function resetRolesUi() {
    roleSelectOptions.value = [];
    selectedRoleIds.value = [];
    baselineRoleIds.value = [];
  }

  async function syncBoundRolesFromServer(employeeId: string, tenantId?: string) {
    const bound = await listEmployeeRoles(employeeId, tenantId);
    const ids = roleIdsFromApi(bound);
    selectedRoleIds.value = [...ids];
    baselineRoleIds.value = [...ids];
  }

  async function openRolesModal(subject: IamRoleBindingSubject) {
    if (!canOpenRolesModal.value) return;
    roleBindingSubject.value = subject;
    showRoles.value = true;
    resetRolesUi();
    rolesLoading.value = false;

    const tid = resolveTenant?.() ?? auth.tenantId;
    if (!tid) return;

    rolesLoading.value = true;
    try {
      const [allRoles] = await Promise.all([
        listRoles(tid),
        syncBoundRolesFromServer(subject.id, tid),
      ]);
      roleSelectOptions.value = allRoles.map((r) => ({
        label: `${r.name}（${r.code}）`,
        value: r.id,
      }));
    } catch (e: unknown) {
      message.error(errText(e, t('role.loadFailed')));
      showRoles.value = false;
      roleBindingSubject.value = null;
    } finally {
      rolesLoading.value = false;
    }
  }

  async function submitRoleBinding() {
    const row = roleBindingSubject.value;
    const tid = resolveTenant?.() ?? auth.tenantId;
    if (!row || !tid || !canSaveRoleBinding.value) return;

    const prev = new Set(baselineRoleIds.value);
    const next = new Set(selectedRoleIds.value);
    const toAdd = [...next].filter((id) => !prev.has(id));
    const toRemove = [...prev].filter((id) => !next.has(id));

    if (toAdd.length === 0 && toRemove.length === 0) {
      message.info(t('role.unchanged'));
      showRoles.value = false;
      return;
    }

    rolesSaving.value = true;
    try {
      for (const role_id of toAdd) {
        await assignEmployeeRole(row.id, { role_id }, tid);
      }
      for (const role_id of toRemove) {
        await removeEmployeeRole(row.id, { role_id }, tid);
      }
      baselineRoleIds.value = [...selectedRoleIds.value];
      message.success(
        row.id === auth.meId ? t('role.assignmentSaved') : t('role.assignmentSignInRequired'),
      );
      showRoles.value = false;
      if (row.id === auth.meId) {
        await auth.refreshNavigation();
        await auth.refreshMyPermissions();
      }
    } catch (e: unknown) {
      message.error(errText(e, t('role.saveFailed')));
      try {
        await syncBoundRolesFromServer(row.id, tid);
      } catch {
        /* 不覆盖首错 */
      }
    } finally {
      rolesSaving.value = false;
    }
  }

  return {
    canOpenRolesModal,
    canSaveRoleBinding,
    showRoles,
    roleBindingSubject,
    rolesLoading,
    rolesSaving,
    roleSelectOptions,
    selectedRoleIds,
    rolesModalTitle,
    openRolesModal,
    submitRoleBinding,
  };
}
