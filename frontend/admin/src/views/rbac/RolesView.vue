<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="reloadRoles" @reset="resetSearch">
      <template #search>
        <ListPageSearchField :label="t('角色名称')">
          <n-input
            v-model:value="nameKeyword"
            clearable
            :placeholder="t('请输入角色名称')"
            @keyup.enter="reloadRoles"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('角色编码')">
          <n-input
            v-model:value="codeKeyword"
            clearable
            :placeholder="t('请输入角色编码')"
            @keyup.enter="reloadRoles"
          />
        </ListPageSearchField>
      </template>

      <template #actions>
        <n-button
          v-if="auth.hasButton('admin:rbac:roles:create')"
          type="primary"
          size="small"
          :disabled="!effectiveTenantId"
          @click="openCreate"
        >
          {{ t('新增角色') }}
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
    :title="editingRoleId ? t('编辑角色') : t('新增角色')"
    style="width: min(560px, 95vw)"
  >
    <n-form label-placement="left" :label-width="90">
      <n-form-item :label="t('角色名称')">
        <n-input v-model:value="roleForm.name" :placeholder="t('请输入角色名称')" />
      </n-form-item>
      <n-form-item :label="t('角色编码')">
        <n-input v-model:value="roleForm.code" :placeholder="t('请输入角色编码')" />
      </n-form-item>
      <n-form-item :label="t('描述')">
        <n-input
          v-model:value="roleForm.description"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
        />
      </n-form-item>
    </n-form>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showRoleModal = false">{{ t('取消') }}</n-button>
        <n-button type="primary" @click="submitRole">{{ t('确定') }}</n-button>
      </n-space>
    </template>
  </n-modal>

  <n-modal
    v-model:show="showPermModal"
    preset="card"
    :title="t('分配权限')"
    style="width: min(980px, 95vw)"
  >
    <permission-tree-transfer
      v-model="selectedPermCodes"
      :permissions="permissionListForTransfer"
    />
    <template #footer>
      <n-space justify="end">
        <n-button @click="showPermModal = false">{{ t('取消') }}</n-button>
        <n-button type="primary" @click="submitRolePerms" :disabled="!activeRoleId">{{
          t('确定')
        }}</n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<script setup lang="ts">
import { t } from '@/i18n';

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
  useMessage,
  useDialog,
  type DataTableColumns,
} from 'naive-ui';
import {
  createRole,
  deleteRole,
  getRolePermissions,
  grantRolePermissions,
  listRoles,
  listTenantPoolPermissions,
  listTenants,
  updateRole,
  type IamRole,
  type PermissionDetail,
} from '@/modules/iam/api';
import { useAuthStore } from '@/stores/auth';
import { permBtnDirective } from '@/directives/perm-btn';
import PermissionTreeTransfer from './PermissionTreeTransfer.vue';

const message = useMessage();
const dialog = useDialog();
const auth = useAuthStore();
const loading = ref(false);
/** 当前登录主体所属租户（JWT `tenant_id`）；全局 super_admin 无租户时为租户列表首项，仅供接口 query。 */
const effectiveTenantId = ref('');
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
const permissionListForTransfer = ref<PermissionDetail[]>([]);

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

async function resolveEffectiveTenantId(): Promise<boolean> {
  const jwtTid = auth.tenantId?.trim();
  if (jwtTid) {
    effectiveTenantId.value = jwtTid;
    return true;
  }
  try {
    const ts = await listTenants();
    const id = ts[0]?.id?.trim() ?? '';
    effectiveTenantId.value = id;
    if (!id) {
      message.error(t('无可用租户，无法加载角色'));
      return false;
    }
    return true;
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('解析租户失败'));
    return false;
  }
}

async function reloadRoles() {
  if (!effectiveTenantId.value) return;
  page.value = 1;
  loading.value = true;
  try {
    roles.value = await listRoles(effectiveTenantId.value);
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('加载角色失败'));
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
  roleForm.value = {
    code: row.code,
    name: row.name,
    description: row.description || '',
  };
  showRoleModal.value = true;
}

async function submitRole() {
  if (!effectiveTenantId.value) {
    message.warning(t('缺少租户上下文'));
    return;
  }
  const payload = {
    code: roleForm.value.code.trim(),
    name: roleForm.value.name.trim(),
    description: roleForm.value.description.trim() || undefined,
  };
  if (!payload.code || !payload.name) {
    message.warning(t('请填写完整角色信息'));
    return;
  }
  try {
    if (editingRoleId.value) {
      await updateRole(editingRoleId.value, payload, effectiveTenantId.value);
      message.success(t('角色更新成功'));
    } else {
      await createRole(payload, effectiveTenantId.value);
      message.success(t('角色创建成功'));
    }
    showRoleModal.value = false;
    await reloadRoles();
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('保存角色失败'));
  }
}

async function openPermAssign(row: IamRole) {
  activeRoleId.value = row.id;
  showPermModal.value = true;
  try {
    const [poolPerms, selected] = await Promise.all([
      listTenantPoolPermissions(effectiveTenantId.value),
      getRolePermissions(row.id, effectiveTenantId.value),
    ]);
    permissionListForTransfer.value = poolPerms;
    selectedPermCodes.value = selected;
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('加载权限分配数据失败'));
  }
}

async function submitRolePerms() {
  if (!activeRoleId.value) return;
  try {
    selectedPermCodes.value = await grantRolePermissions(
      activeRoleId.value,
      selectedPermCodes.value,
      effectiveTenantId.value,
    );
    message.success(t('权限分配成功'));
    showPermModal.value = false;
    await reloadRoles();
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('保存权限分配失败'));
  }
}

function doDelete(row: IamRole) {
  dialog.warning({
    title: t('确认删除'),
    content: t('删除“') + row.name + t('”？现有授权也会受到影响。'),
    positiveText: t('删除'),
    negativeText: t('取消'),
    onPositiveClick: () => performDelete(row),
  });
}
async function performDelete(row: IamRole) {
  try {
    await deleteRole(row.id, effectiveTenantId.value);
    message.success(t('角色删除成功'));
    await reloadRoles();
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('删除角色失败'));
  }
}

function permLink(text: string, perm: string, props: Record<string, unknown>) {
  return withDirectives(h('a', props, text), [[permBtnDirective, perm]]);
}

const columns = computed<DataTableColumns<IamRole>>(() => [
  { title: t('角色名称'), key: 'name' },
  { title: t('角色编码'), key: 'code' },
  { title: t('描述'), key: 'description', render: (r) => r.description || '—' },
  {
    title: t('操作'),
    key: 'actions',
    render: (r) =>
      h('div', { style: 'display:flex;gap:8px;flex-wrap:wrap;' }, [
        permLink(t('编辑'), 'admin:rbac:roles:update', {
          style: 'cursor:pointer;color:#2080f0;',
          onClick: () => openEdit(r),
        }),
        permLink(t('分配权限'), 'admin:rbac:roles:assign', {
          style: 'cursor:pointer;color:#2080f0;',
          onClick: () => {
            void openPermAssign(r);
          },
        }),
        permLink(t('删除'), 'admin:rbac:roles:delete', {
          style: 'cursor:pointer;color:#d03050;',
          onClick: () => {
            void doDelete(r);
          },
        }),
      ]),
  },
]);

onMounted(async () => {
  try {
    const ok = await resolveEffectiveTenantId();
    if (ok) await reloadRoles();
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('初始化失败'));
  }
});
</script>
