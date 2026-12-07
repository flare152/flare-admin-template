<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="reloadRoles" @reset="resetSearch">
      <template #search>
        <ListPageSearchField :label="t('role.name')">
          <n-input
            v-model:value="nameKeyword"
            clearable
            :placeholder="t('role.namePlaceholder')"
            @keyup.enter="reloadRoles"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('role.code')">
          <n-input
            v-model:value="codeKeyword"
            clearable
            :placeholder="t('role.codePlaceholder')"
            @keyup.enter="reloadRoles"
          />
        </ListPageSearchField>
      </template>

      <template #actions>
        <n-button v-if="canCreate" type="primary" size="small" @click="openCreate">
          {{ t('role.create') }}
        </n-button>
      </template>

      <template #table>
        <n-data-table flex-height :columns="columns" :data="pagedRoles" striped />
      </template>

      <template #pagination>
        <n-pagination
          v-model:page="page"
          :page-size="pageSize"
          :item-count="filteredRoles.length"
          show-size-picker
          :page-sizes="[10, 20, 50]"
          @update:page-size="onPageSize"
        />
      </template>
    </ListPage>
  </section>

  <n-modal
    v-model:show="showRoleModal"
    preset="card"
    :title="editingRoleId ? t('role.edit') : t('role.create')"
    style="width: min(560px, 95vw)"
  >
    <n-form label-placement="left" :label-width="90">
      <n-form-item :label="t('role.name')">
        <n-input v-model:value="roleForm.name" :placeholder="t('role.namePlaceholder')" />
      </n-form-item>
      <n-form-item :label="t('role.code')">
        <n-input v-model:value="roleForm.code" :placeholder="t('role.codePlaceholder')" />
      </n-form-item>
      <n-form-item :label="t('permission.description')">
        <n-input
          v-model:value="roleForm.description"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
        />
      </n-form-item>
    </n-form>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showRoleModal = false">{{ t('common.cancel') }}</n-button>
        <n-button type="primary" @click="submitRole">{{ t('common.confirm') }}</n-button>
      </n-space>
    </template>
  </n-modal>

  <n-modal
    v-model:show="showPermModal"
    preset="card"
    :title="t('role.assign')"
    style="width: min(980px, 95vw)"
  >
    <n-transfer
      v-model:value="selectedPermCodes"
      :options="permissionOptions"
      source-filterable
      target-filterable
      virtual-scroll
      style="height: 480px"
    />
    <template #footer>
      <n-space justify="end">
        <n-button @click="showPermModal = false">{{ t('common.cancel') }}</n-button>
        <n-button type="primary" @click="submitRolePerms" :disabled="!activeRoleId">{{
          t('common.confirm')
        }}</n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<script setup lang="ts">
import { t } from '@/i18n';
import { computed, h, onMounted } from 'vue';
import { ListPage, ListPageSearchField } from '@/components/ListPage';
import {
  NButton,
  NDataTable,
  NForm,
  NFormItem,
  NInput,
  NModal,
  NPagination,
  NSpace,
  NTransfer,
  type DataTableColumns,
} from 'naive-ui';
import { useRoles, type IamRole } from '@/viewmodels/rbac/useRoles';
const {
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
} = useRoles();

const link = (text: string, props: Record<string, unknown>) => h('a', props, text);

const columns = computed<DataTableColumns<IamRole>>(() => [
  { title: t('role.name'), key: 'name' },
  { title: t('role.code'), key: 'code' },
  { title: t('permission.description'), key: 'description', render: (r) => r.description || '—' },
  {
    title: t('common.actions'),
    key: 'actions',
    // Code-owned roles are fixed; only custom roles can be edited.
    render: (r) =>
      r.builtin_key
        ? t('role.builtin')
        : h('div', { style: 'display:flex;gap:8px;flex-wrap:wrap;' }, [
            canUpdate.value
              ? link(t('common.edit'), {
                  style: 'cursor:pointer;color:var(--console-blue);',
                  onClick: () => openEdit(r),
                })
              : null,
            canAssign.value
              ? link(t('role.assign'), {
                  style: 'cursor:pointer;color:var(--console-blue);',
                  onClick: () => void openPermAssign(r),
                })
              : null,
            canDelete.value
              ? link(t('common.delete'), {
                  style: 'cursor:pointer;color:#d03050;',
                  onClick: () => doDelete(r),
                })
              : null,
          ]),
  },
]);

onMounted(reloadRoles);
</script>
