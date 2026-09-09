<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="searchEmployees" @reset="resetSearch">
      <template #search>
        <ListPageSearchField v-if="!auth.tenantId" :label="t('user.targetTenant')"
          ><n-select
            v-model:value="selectedTenant"
            :options="tenantOptions"
            :placeholder="t('user.tenantPlaceholder')"
            @update:value="
              page = 1;
              reload();
            "
        /></ListPageSearchField>
        <ListPageSearchField :label="t('user.username')">
          <n-input
            v-model:value="filters.username"
            clearable
            :placeholder="t('user.usernamePlaceholder')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('user.displayName')">
          <n-input
            v-model:value="filters.display_name"
            clearable
            :placeholder="t('user.displayNamePlaceholder')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('user.phone')">
          <n-input
            v-model:value="filters.phone"
            clearable
            :placeholder="t('user.phonePlaceholder')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
      </template>

      <template #search-extra>
        <ListPageSearchField :label="t('user.email')">
          <n-input
            v-model:value="filters.email"
            clearable
            :placeholder="t('user.emailPlaceholder')"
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
      <n-form-item :label="t('user.attrs')">
        <n-input
          v-model:value="form.attrs_raw"
          type="textarea"
          :rows="6"
          :placeholder="t('user.attrsPlaceholder')"
        />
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
      <n-alert type="info" :bordered="false">
        {{ t('user.passwordHelp') }}
      </n-alert>
      <n-form label-placement="left" :label-width="88">
        <n-form-item :label="t('user.newPassword')">
          <n-input
            v-model:value="pwdForm.password"
            type="password"
            show-password-on="click"
            clearable
            :disabled="!!pwdResultPlain"
            :placeholder="t('user.newPasswordPlaceholder')"
          />
        </n-form-item>
      </n-form>
      <template v-if="pwdResultPlain">
        <n-alert type="success" :bordered="false" :title="t('user.generatedPassword')">
          <n-space vertical :size="8" style="margin-top: 8px; width: 100%">
            <n-input readonly :value="pwdResultPlain" />
            <n-button type="primary" secondary size="small" @click="copyPwdResult">{{
              t('user.copy')
            }}</n-button>
          </n-space>
        </n-alert>
      </template>
    </n-space>
    <template #footer>
      <n-space justify="end">
        <n-button @click="closePwdModal">{{
          pwdResultPlain ? t('common.close') : t('common.cancel')
        }}</n-button>
        <n-button
          v-if="!pwdResultPlain"
          type="primary"
          :loading="pwdSubmitting"
          @click="submitPwdModal"
        >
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
      <n-alert v-if="!auth.tenantId" type="warning" :bordered="false">
        {{ t('user.tenantRequired') }}
      </n-alert>
      <n-alert v-else type="info" :bordered="false">
        {{ t('user.assignmentHelp') }}
      </n-alert>
      <n-alert
        v-if="auth.tenantId && canOpenRolesModal && !canSaveRoleBinding"
        type="warning"
        :bordered="false"
      >
        {{ t('user.assignmentsReadOnly') }}
      </n-alert>
      <n-spin :show="rolesLoading">
        <n-select
          v-model:value="selectedRoleIds"
          multiple
          filterable
          clearable
          :options="roleSelectOptions"
          :disabled="!canSaveRoleBinding || !auth.tenantId"
          :placeholder="t('user.rolesPlaceholder')"
        />
      </n-spin>
    </n-space>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showRoles = false">{{ t('settings.off') }}</n-button>
        <n-button
          v-if="canSaveRoleBinding"
          type="primary"
          :loading="rolesSaving"
          :disabled="!auth.tenantId || !roleBindingSubject"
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
  NPopconfirm,
  NSelect,
  NSpace,
  NSpin,
  NSwitch,
  useMessage,
  type DataTableColumns,
} from 'naive-ui';
import { permBtnDirective } from '@/directives/perm-btn';
import {
  RBAC_ASSIGNMENT_MANAGE,
  RBAC_ASSIGNMENT_VIEW,
  RBAC_EMPLOYEES_ASSIGN_ROLES,
  RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE,
  useIamRoleBinding,
} from '@/composables/useIamRoleBinding';
import { useAuthStore } from '@/stores/auth';
import {
  createEmployee,
  deleteEmployee,
  listEmployees,
  listTenants,
  setEmployeePassword,
  updateEmployee,
  type IamEmployee,
} from '@/modules/iam/api';

const message = useMessage();
const auth = useAuthStore();
const selectedTenant = ref(auth.tenantId);
const tenantOptions = ref<{ label: string; value: string }[]>([]);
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

/** 与 compositor.canOpenRolesModal 一致；供表格渲染（避免 directive 只绑单码） */
const showRoleAssignBtn = computed(() => {
  const c = auth.permissionCodes;
  return (
    c.includes(RBAC_EMPLOYEES_ASSIGN_ROLES) ||
    c.includes(RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE) ||
    c.includes(RBAC_ASSIGNMENT_VIEW) ||
    c.includes(RBAC_ASSIGNMENT_MANAGE)
  );
});

const loading = ref(false);
const rows = ref<IamEmployee[]>([]);
const page = ref(1);
const pageSize = ref(12);
const itemCount = ref(0);
const filters = ref({
  username: '',
  display_name: '',
  phone: '',
  email: '',
});
const showModal = ref(false);
const editingId = ref('');
const form = ref({
  username: '',
  password: '',
  display_name: '',
  avatar: '',
  phone: '',
  email: '',
  attrs_raw: '{}',
  is_active: true,
});

const showPwdModal = ref(false);
const pwdSubmitting = ref(false);
const pwdTitle = ref(t('login.password'));
const pwdResultPlain = ref('');
const pwdSubject = ref<IamEmployee | null>(null);
const pwdForm = ref({ password: '' });

function openPwdModal(row: IamEmployee) {
  pwdSubject.value = row;
  pwdTitle.value = t('user.passwordTitle', { p0: (row.display_name ?? '').trim() || row.username });
  pwdForm.value = { password: '' };
  pwdResultPlain.value = '';
  showPwdModal.value = true;
}

function closePwdModal() {
  const hadResult = Boolean(pwdResultPlain.value);
  showPwdModal.value = false;
  pwdSubject.value = null;
  pwdForm.value = { password: '' };
  pwdResultPlain.value = '';
  if (hadResult) void reload();
}

async function submitPwdModal() {
  const row = pwdSubject.value;
  if (!row) return;
  pwdSubmitting.value = true;
  try {
    const raw = pwdForm.value.password.trim();
    const body = raw ? { password: raw } : {};
    const res = await setEmployeePassword(row.id, body, selectedTenant.value.trim() || undefined);
    if (res.new_password) {
      pwdResultPlain.value = res.new_password;
      message.success(t('user.passwordReset'));
    } else {
      message.success(t('user.passwordUpdated'));
      closePwdModal();
      await reload();
    }
  } catch (e: unknown) {
    notifyError(e, message.error);
  } finally {
    pwdSubmitting.value = false;
  }
}

async function copyPwdResult() {
  const passwordText = pwdResultPlain.value;
  if (!passwordText) return;
  try {
    await navigator.clipboard.writeText(passwordText);
    message.success(t('user.copied'));
  } catch {
    message.error(t('user.copyFailed'));
  }
}

async function confirmDeleteEmployee(row: IamEmployee) {
  try {
    await deleteEmployee(row.id, selectedTenant.value.trim() || undefined);
    message.success(t('common.deleted'));
    await reload();
  } catch (e: unknown) {
    notifyError(e, message.error);
  }
}

async function reload() {
  loading.value = true;
  try {
    const offset = (page.value - 1) * pageSize.value;
    const f = filters.value;
    const data = await listEmployees({
      limit: pageSize.value,
      offset,
      username: f.username.trim() || undefined,
      display_name: f.display_name.trim() || undefined,
      phone: f.phone.trim() || undefined,
      email: f.email.trim() || undefined,
      tenant_id: selectedTenant.value.trim() || undefined,
    });
    rows.value = data;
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
  filters.value = { username: '', display_name: '', phone: '', email: '' };
  page.value = 1;
  void reload();
}

function onPageSize(n: number) {
  pageSize.value = n;
  page.value = 1;
  void reload();
}

function openCreate() {
  editingId.value = '';
  form.value = {
    username: '',
    password: '',
    display_name: '',
    avatar: '',
    phone: '',
    email: '',
    attrs_raw: '{}',
    is_active: true,
  };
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
    attrs_raw: JSON.stringify(row.attrs && typeof row.attrs === 'object' ? row.attrs : {}, null, 2),
    is_active: row.is_active,
  };
  showModal.value = true;
}

function permLink(text: string, perm: string, props: Record<string, unknown>) {
  return withDirectives(h('a', props, text), [[permBtnDirective, perm]]);
}

async function submitModal() {
  const u = form.value.username.trim();
  if (!editingId.value) {
    if (!u || !form.value.password.trim()) {
      message.warning(t('user.credentialsRequired'));
      return;
    }
  }
  let attrs: Record<string, unknown> = {};
  const raw = form.value.attrs_raw.trim();
  if (raw) {
    try {
      const parsed = JSON.parse(raw) as unknown;
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        message.warning(t('user.attrsObjectRequired'));
        return;
      }
      attrs = parsed as Record<string, unknown>;
    } catch {
      message.warning(t('user.attrsInvalid'));
      return;
    }
  }
  try {
    if (editingId.value) {
      await updateEmployee(editingId.value, {
        display_name: form.value.display_name.trim() || undefined,
        is_active: form.value.is_active,
        avatar: form.value.avatar.trim() || undefined,
        phone: form.value.phone.trim() || undefined,
        email: form.value.email.trim() || undefined,
        attrs,
      });
      message.success(t('common.saved'));
    } else {
      await createEmployee(
        {
          username: u,
          password: form.value.password.trim(),
          display_name: form.value.display_name.trim() || undefined,
          avatar: form.value.avatar.trim() || undefined,
          phone: form.value.phone.trim() || undefined,
          email: form.value.email.trim() || undefined,
          attrs,
        },
        selectedTenant.value.trim() || undefined,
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
            if (showRoleAssignBtn.value) {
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
            cells.push(
              h(
                NPopconfirm,
                {
                  onPositiveClick: () => {
                    void confirmDeleteEmployee(r);
                    return true;
                  },
                },
                {
                  trigger: () =>
                    withDirectives(
                      h(NButton, { size: 'tiny', type: 'error', secondary: true }, () =>
                        t('common.delete'),
                      ),
                      [[permBtnDirective, 'admin:rbac:employees:delete']],
                    ),
                  default: () => t('user.deleteConfirmation'),
                },
              ),
            );
            return cells;
          },
        },
      ),
  },
]);

onMounted(async () => {
  if (!auth.tenantId) {
    try {
      const tenants = await listTenants();
      tenantOptions.value = tenants.map((t) => ({ label: t.name, value: t.id }));
      selectedTenant.value = tenants[0]?.id || '';
    } catch (e) {
      notifyError(e, message.error);
    }
  }
  await reload();
});
</script>
