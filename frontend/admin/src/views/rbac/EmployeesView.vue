<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="searchEmployees" @reset="resetSearch">
      <template #search>
        <ListPageSearchField
          v-if="!auth.tenantId && tenantOptions.length"
          :label="t('user.targetTenant')"
          ><n-select
            v-model:value="selectedTenant"
            :options="tenantOptions"
            :placeholder="t('user.tenantPlaceholder')"
            @update:value="searchEmployees"
        /></ListPageSearchField>
        <ListPageSearchField :label="t('common.keyword')">
          <n-input
            v-model:value="keyword"
            clearable
            :placeholder="t('user.keywordPlaceholder')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
      </template>

      <template #actions>
        <n-button
          v-if="auth.hasButton('admin:rbac:employees:create')"
          type="primary"
          size="small"
          @click="openCreate"
          >{{ t('user.create') }}</n-button
        >
      </template>

      <template #table>
        <n-data-table flex-height :columns="columns" :data="rows" striped />
      </template>

      <template #pagination>
        <n-pagination
          v-model:page="page"
          :page-size="pageSize"
          :item-count="itemCount"
          show-size-picker
          :page-sizes="[12, 24, 50]"
          @update:page="reload"
          @update:page-size="onPageSize"
        />
      </template>
    </ListPage>
  </section>

  <n-modal
    v-model:show="showModal"
    preset="card"
    :title="editingId ? t('user.edit') : t('user.create')"
    style="width: min(600px, 95vw)"
  >
    <n-form label-placement="left" :label-width="96">
      <n-form-item :label="t('user.username')">
        <n-input
          v-model:value="form.username"
          :disabled="!!editingId"
          :placeholder="t('user.account')"
        />
      </n-form-item>
      <n-form-item v-if="!editingId" :label="t('login.password')">
        <n-input
          v-model:value="form.password"
          type="password"
          show-password-on="click"
          :placeholder="t('user.initialPassword')"
        />
      </n-form-item>
      <n-form-item :label="t('user.displayName')">
        <n-input v-model:value="form.display_name" :placeholder="t('user.displayNameHelp')" />
      </n-form-item>
      <n-form-item :label="t('user.avatarUrl')">
        <n-input v-model:value="form.avatar" clearable :placeholder="t('user.avatarPlaceholder')" />
      </n-form-item>
      <n-form-item :label="t('user.mobile')">
        <n-input v-model:value="form.phone" clearable :placeholder="t('common.optional')" />
      </n-form-item>
      <n-form-item :label="t('user.email')">
        <n-input v-model:value="form.email" clearable :placeholder="t('common.optional')" />
      </n-form-item>
      <n-form-item v-if="editingId" :label="t('common.enabled')">
        <n-switch v-model:value="form.is_active" />
      </n-form-item>
    </n-form>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showModal = false">{{ t('common.cancel') }}</n-button>
        <n-button type="primary" @click="submitModal">{{ t('common.confirm') }}</n-button>
      </n-space>
    </template>
  </n-modal>

  <n-modal
    v-model:show="showPwdModal"
    preset="card"
    :title="pwdTitle"
    style="width: min(480px, 95vw)"
  >
    <n-space vertical :size="14">
      <n-alert type="info" :bordered="false">{{ t('user.passwordHelp') }}</n-alert>
      <n-form label-placement="left" :label-width="88">
        <n-form-item :label="t('user.newPassword')">
          <n-input
            v-model:value="pwdForm.password"
            type="password"
            show-password-on="click"
            clearable
            :placeholder="t('user.newPasswordPlaceholder')"
          />
        </n-form-item>
      </n-form>
    </n-space>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showPwdModal = false">{{ t('common.cancel') }}</n-button>
        <n-button type="primary" :loading="pwdSubmitting" @click="submitPwdModal">
          {{ t('common.confirm') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>

  <n-modal
    v-model:show="showRoles"
    preset="card"
    :title="rolesModalTitle"
    style="width: min(520px, 95vw)"
  >
    <n-space vertical size="medium" style="width: 100%">
      <n-alert type="info" :bordered="false">{{ t('user.assignmentHelp') }}</n-alert>
      <n-alert v-if="canOpenRolesModal && !canSaveRoleBinding" type="warning" :bordered="false">
        {{ t('user.assignmentsReadOnly') }}
      </n-alert>
      <n-spin :show="rolesLoading">
        <n-select
          v-model:value="selectedRoleIds"
          multiple
          filterable
          clearable
          :options="roleSelectOptions"
          :disabled="!canSaveRoleBinding"
          :placeholder="t('user.rolesPlaceholder')"
        />
      </n-spin>
    </n-space>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showRoles = false">{{ t('common.close') }}</n-button>
        <n-button
          v-if="canSaveRoleBinding"
          type="primary"
          :loading="rolesSaving"
          :disabled="!roleBindingSubject"
          @click="submitRoleBinding"
        >
          {{ t('user.saveAssignments') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<script setup lang="ts">
import { notifyError } from '@/api/errors';
import { t } from '@/i18n';

import { computed, h, onMounted, ref, withDirectives } from 'vue';
import { ListPage, ListPageSearchField } from '@/components/ListPage';
import {
  NAlert,
  NButton,
  NDataTable,
  NForm,
  NFormItem,
  NInput,
  NModal,
  NPagination,
  NSelect,
  NSpace,
  NSpin,
  NSwitch,
  useMessage,
  type DataTableColumns,
} from 'naive-ui';
import { permBtnDirective } from '@/directives/perm-btn';
import { useIamRoleBinding } from '@/composables/useIamRoleBinding';
import { useAuditReason } from '@/composables/useAuditReason';
import { useAuthStore } from '@/stores/auth';
import {
  createEmployee,
  deleteEmployee,
  listEmployees,
  listTenants,
  resetEmployeeMfa,
  setEmployeePassword,
  updateEmployee,
  type IamEmployee,
} from '@/modules/iam/api';

const message = useMessage();
const auth = useAuthStore();
const confirmWithReason = useAuditReason();
/** Platform staff may target one tenant; empty means the platform scope. */
const selectedTenant = ref('');
const tenantOptions = ref<{ label: string; value: string }[]>([]);
const tenant = () => selectedTenant.value || undefined;
const {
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
} = useIamRoleBinding(() => selectedTenant.value);

const loading = ref(false);
const rows = ref<IamEmployee[]>([]);
const page = ref(1);
const pageSize = ref(12);
const itemCount = ref(0);
const keyword = ref('');
const showModal = ref(false);
const editingId = ref('');
const blank = () => ({
  username: '',
  password: '',
  display_name: '',
  avatar: '',
  phone: '',
  email: '',
  is_active: true,
});
const form = ref(blank());

const showPwdModal = ref(false);
const pwdSubmitting = ref(false);
const pwdTitle = ref(t('login.password'));
const pwdSubject = ref<IamEmployee | null>(null);
const pwdForm = ref({ password: '' });

const label = (row: IamEmployee) => (row.display_name ?? '').trim() || row.username;

function openPwdModal(row: IamEmployee) {
  pwdSubject.value = row;
  pwdTitle.value = t('user.passwordTitle', { p0: label(row) });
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
    await reload();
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
    t('user.resetMfaConfirmation', { name: label(row) }),
    async (reason) => {
      await resetEmployeeMfa(row.id, reason, tenant());
      message.success(t('user.mfaReset'));
      await reload();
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
    // The list has no total; one extra page stays reachable while a page is full.
    itemCount.value =
      data.length < pageSize.value ? offset + data.length : offset + data.length + 1;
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

function permLink(text: string, perm: string, props: Record<string, unknown>) {
  return withDirectives(h('a', props, text), [[permBtnDirective, perm]]);
}

async function submitModal() {
  const f = form.value;
  const u = f.username.trim();
  const display_name = f.display_name.trim() || u;
  const optional = (v: string) => v.trim() || null;
  try {
    if (editingId.value) {
      await updateEmployee(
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

function optStr(v: string | null | undefined) {
  return v && String(v).trim() ? String(v).trim() : '—';
}

const columns = computed<DataTableColumns<IamEmployee>>(() => [
  { title: t('user.username'), key: 'username', width: 140 },
  { title: t('user.displayName'), key: 'display_name', minWidth: 100 },
  {
    title: t('user.avatar'),
    key: 'avatar',
    width: 56,
    render: (r) =>
      r.avatar
        ? h('img', {
            src: r.avatar,
            alt: '',
            style: 'width:32px;height:32px;border-radius:4px;object-fit:cover;',
          })
        : '—',
  },
  { title: t('user.phone'), key: 'phone', width: 120, render: (r) => optStr(r.phone) },
  {
    title: t('user.email'),
    key: 'email',
    minWidth: 160,
    ellipsis: { tooltip: true },
    render: (r) => optStr(r.email),
  },
  {
    title: t('user.passwordSet'),
    key: 'has_password',
    width: 88,
    render: (r) => (r.has_password ? t('common.yes') : t('common.no')),
  },
  {
    title: t('common.enabled'),
    key: 'is_active',
    width: 72,
    render: (r) => (r.is_active ? t('common.yes') : t('common.no')),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 300,
    render: (r) =>
      h(
        NSpace,
        { size: 6, wrap: true },
        {
          default: () => {
            const cells: ReturnType<typeof h>[] = [
              permLink(t('common.edit'), 'admin:rbac:employees:update', {
                style: 'cursor:pointer;color:#2080f0;',
                onClick: () => openEdit(r),
              }),
            ];
            if (canOpenRolesModal.value) {
              cells.push(
                h(
                  NButton,
                  {
                    size: 'tiny',
                    type: 'primary',
                    secondary: true,
                    onClick: () =>
                      void openRolesModal({
                        id: r.id,
                        username: r.username,
                        label: (r.display_name ?? '').trim() || r.username,
                      }),
                  },
                  () => t('user.assignRoles'),
                ),
              );
            }
            cells.push(
              withDirectives(
                h(
                  NButton,
                  {
                    size: 'tiny',
                    type: 'primary',
                    secondary: true,
                    onClick: () => openPwdModal(r),
                  },
                  () => t('login.password'),
                ),
                [[permBtnDirective, 'admin:rbac:employees:password']],
              ),
            );
            if (r.mfa_state === 'bound' || r.mfa_state === 'pending')
              cells.push(
                withDirectives(
                  h(
                    NButton,
                    { size: 'tiny', secondary: true, onClick: () => confirmResetMfa(r) },
                    () => t('user.resetMfa'),
                  ),
                  [[permBtnDirective, 'admin:rbac:employees:password']],
                ),
              );
            cells.push(
              withDirectives(
                h(
                  NButton,
                  {
                    size: 'tiny',
                    type: 'error',
                    secondary: true,
                    onClick: () => confirmDeleteEmployee(r),
                  },
                  () => t('common.delete'),
                ),
                [[permBtnDirective, 'admin:rbac:employees:delete']],
              ),
            );
            return cells;
          },
        },
      ),
  },
]);

onMounted(async () => {
  // Tenant scoping is optional for platform staff and needs the tenant catalog.
  if (!auth.tenantId && auth.hasButton('catalog:tenants:read')) {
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
});
</script>
