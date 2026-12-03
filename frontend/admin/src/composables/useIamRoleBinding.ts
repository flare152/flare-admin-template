import { t } from '@/i18n';
import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { useAuthStore } from '@/stores/auth';
import { notifyError } from '@/api/errors';
import {
  assignEmployeeRole,
  listEmployeeRoles,
  listRoles,
  removeEmployeeRole,
} from '@/modules/iam/api';

/** Viewing an employee's roles needs the read code; changing them needs `:manage`. */
export const RBAC_EMPLOYEES_ASSIGN_ROLES = 'admin:rbac:employees:assign_roles';
export const RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE = 'admin:rbac:employees:assign_roles:manage';

export type IamRoleBindingSubject = { id: string; username: string; label: string };

/** Employee to role bindings inside the scope `resolveTenant` names (empty: caller's own scope). */
export function useIamRoleBinding(resolveTenant: () => string) {
  const auth = useAuthStore();
  const message = useMessage();

  const canOpenRolesModal = computed(
    () =>
      auth.hasButton(RBAC_EMPLOYEES_ASSIGN_ROLES) ||
      auth.hasButton(RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE),
  );
  const canSaveRoleBinding = computed(() => auth.hasButton(RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE));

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

  const tenant = () => resolveTenant() || undefined;

  async function syncBoundRoles(employeeId: string) {
    const ids = (await listEmployeeRoles(employeeId, tenant())).map((b) => b.role_id);
    selectedRoleIds.value = [...ids];
    baselineRoleIds.value = [...ids];
  }

  async function openRolesModal(subject: IamRoleBindingSubject) {
    if (!canOpenRolesModal.value) return;
    roleBindingSubject.value = subject;
    showRoles.value = true;
    roleSelectOptions.value = [];
    selectedRoleIds.value = [];
    baselineRoleIds.value = [];
    rolesLoading.value = true;
    try {
      const [allRoles] = await Promise.all([listRoles(tenant()), syncBoundRoles(subject.id)]);
      roleSelectOptions.value = allRoles.map((r) => ({
        label: `${r.name} (${r.code})`,
        value: r.id,
      }));
    } catch (e: unknown) {
      notifyError(e, message.error);
      showRoles.value = false;
      roleBindingSubject.value = null;
    } finally {
      rolesLoading.value = false;
    }
  }

  async function submitRoleBinding() {
    const row = roleBindingSubject.value;
    if (!row || !canSaveRoleBinding.value) return;
    const prev = new Set(baselineRoleIds.value);
    const next = new Set(selectedRoleIds.value);
    const toAdd = [...next].filter((id) => !prev.has(id));
    const toRemove = [...prev].filter((id) => !next.has(id));
    if (!toAdd.length && !toRemove.length) {
      message.info(t('role.unchanged'));
      showRoles.value = false;
      return;
    }
    rolesSaving.value = true;
    try {
      for (const id of toAdd) await assignEmployeeRole(row.id, id, tenant());
      for (const id of toRemove) await removeEmployeeRole(row.id, id, tenant());
      baselineRoleIds.value = [...selectedRoleIds.value];
      message.success(
        row.id === auth.meId ? t('role.assignmentSaved') : t('role.assignmentSignInRequired'),
      );
      showRoles.value = false;
      if (row.id === auth.meId) await auth.ensureSession(true);
    } catch (e: unknown) {
      notifyError(e, message.error);
      try {
        await syncBoundRoles(row.id);
      } catch {
        /* Keep the first error visible. */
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
