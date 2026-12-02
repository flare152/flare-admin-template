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
        <n-button
          v-if="auth.hasButton('admin:rbac:roles:create')"
          type="primary"
          size="small"
          @click="openCreate"
        >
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
import { notifyError } from '@/api/errors';
import { permissionLabel, t } from '@/i18n';

import { computed, h, onMounted, ref, withDirectives } from 'vue';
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
  useMessage,
  type DataTableColumns,
} from 'naive-ui';
import {
  createRole,
  deleteRole,
  getRolePermissions,
  grantRolePermissions,
  listPermissionCatalog,
  listRoles,
  updateRole,
  type IamRole,
} from '@/modules/iam/api';
import { permBtnDirective } from '@/directives/perm-btn';
import { useAuditReason } from '@/composables/useAuditReason';
import { useAuthStore } from '@/stores/auth';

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

const filteredRoles = computed(() => {
  const nameKw = nameKeyword.value.trim().toLowerCase();
  const codeKw = codeKeyword.value.trim().toLowerCase();
  return roles.value.filter((x) => {
    if (nameKw && !x.name.toLowerCase().includes(nameKw)) return false;
    if (codeKw && !x.code.toLowerCase().includes(codeKw)) return false;
    return true;
  });
});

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
    if (editingRoleId.value) {
      await updateRole(editingRoleId.value, payload);
      message.success(t('role.updated'));
    } else {
      await createRole(payload);
      message.success(t('role.created'));
    }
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
    await reloadRoles();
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

function permLink(text: string, perm: string, props: Record<string, unknown>) {
  return withDirectives(h('a', props, text), [[permBtnDirective, perm]]);
}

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
            permLink(t('common.edit'), 'admin:rbac:roles:update', {
              style: 'cursor:pointer;color:#2080f0;',
              onClick: () => openEdit(r),
            }),
            permLink(t('role.assign'), 'admin:rbac:roles:assign', {
              style: 'cursor:pointer;color:#2080f0;',
              onClick: () => void openPermAssign(r),
            }),
            permLink(t('common.delete'), 'admin:rbac:roles:delete', {
              style: 'cursor:pointer;color:#d03050;',
              onClick: () => doDelete(r),
            }),
          ]),
  },
]);

onMounted(reloadRoles);
</script>
