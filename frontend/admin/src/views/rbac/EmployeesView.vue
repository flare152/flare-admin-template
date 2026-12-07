<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="searchEmployees" @reset="resetSearch">
      <template #search>
        <ListPageSearchField v-if="showTenantPicker" :label="t('user.targetTenant')"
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
        <n-button v-if="canCreate" type="primary" size="small" @click="openCreate">{{
          t('user.create')
        }}</n-button>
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
import { t } from '@/i18n';
import { computed, h, onMounted } from 'vue';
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
  type DataTableColumns,
} from 'naive-ui';
import { employeeLabel, useEmployees, type IamEmployee } from '@/viewmodels/rbac/useEmployees';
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
} = useEmployees();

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
            const cells: ReturnType<typeof h>[] = [];
            if (canUpdate.value)
              cells.push(
                h(
                  'a',
                  {
                    style: 'cursor:pointer;color:var(--console-blue);',
                    onClick: () => openEdit(r),
                  },
                  t('common.edit'),
                ),
              );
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
                        label: employeeLabel(r),
                      }),
                  },
                  () => t('user.assignRoles'),
                ),
              );
            }
            if (canSetPassword.value) {
              cells.push(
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
              );
              if (r.mfa_state === 'bound' || r.mfa_state === 'pending')
                cells.push(
                  h(
                    NButton,
                    { size: 'tiny', secondary: true, onClick: () => confirmResetMfa(r) },
                    () => t('user.resetMfa'),
                  ),
                );
            }
            if (canDelete.value)
              cells.push(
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
              );
            return cells;
          },
        },
      ),
  },
]);

onMounted(start);
</script>
