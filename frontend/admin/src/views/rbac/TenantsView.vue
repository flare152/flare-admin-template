<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { t } from '@/i18n';

import ListPage from '@/components/ListPage/ListPage.vue';
import { ref, h, onMounted, computed, watch } from 'vue';
import { NButton, NSpace, NTag, useMessage, useDialog, type DataTableColumns } from 'naive-ui';
import {
  listTenants,
  createTenant,
  updateTenant,
  deleteTenant,
  listPermissions,
  getTenantPermissions,
  grantTenantPermissions,
  type IamTenant,
  type PermissionDetail,
} from '@/modules/iam/api';
import { isTenantPoolForbiddenPermissionCode } from '@/modules/iam/tenantPoolPolicy';
import PermissionTreeTransfer from './PermissionTreeTransfer.vue';
const message = useMessage(),
  dialog = useDialog(),
  rows = ref<IamTenant[]>([]),
  keyword = ref(''),
  loading = ref(false),
  saving = ref(false),
  show = ref(false),
  editing = ref<IamTenant | null>(null),
  error = ref('');
const blank = () => ({
  code: '',
  name: '',
  is_active: true,
  note: '',
  username: '',
  password: '',
  display_name: '',
});
const form = ref(blank()),
  poolShow = ref(false),
  poolTenant = ref<IamTenant | null>(null),
  permissions = ref<PermissionDetail[]>([]),
  assigned = ref<string[]>([]);
const filtered = computed(() =>
  rows.value.filter((r) => r.name.includes(keyword.value) || r.code.includes(keyword.value)),
);
const page = ref(1);
const pagedRows = computed(() => filtered.value.slice((page.value - 1) * 20, page.value * 20));
watch(filtered, (rows) => {
  page.value = Math.min(page.value, Math.max(1, Math.ceil(rows.length / 20)));
});
async function load() {
  loading.value = true;
  error.value = '';
  try {
    rows.value = await listTenants();
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
function edit(row?: IamTenant) {
  editing.value = row || null;
  form.value = row
    ? {
        ...blank(),
        code: row.code,
        name: row.name,
        is_active: row.is_active,
        note: row.tenant_admin.note || '',
      }
    : blank();
  show.value = true;
}
async function save() {
  saving.value = true;
  try {
    const b = {
      code: form.value.code,
      name: form.value.name,
      is_active: form.value.is_active,
      tenant_admin: { note: form.value.note },
      settings_extra: editing.value?.settings_extra || {},
    };
    if (editing.value) await updateTenant(editing.value.id, b);
    else {
      if (!form.value.username || form.value.password.length < 12)
        throw new Error(t('请填写初始管理员账号和至少 12 位密码'));
      await createTenant({
        ...b,
        initial_admin: {
          username: form.value.username,
          password: form.value.password,
          display_name: form.value.display_name || t('租户管理员'),
        },
      });
    }
    show.value = false;
    message.success(t('租户已保存'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
async function pool(row: IamTenant) {
  try {
    poolTenant.value = row;
    const [all, codes] = await Promise.all([listPermissions(), getTenantPermissions(row.id)]);
    permissions.value = all.filter((p) => !isTenantPoolForbiddenPermissionCode(p.code));
    assigned.value = codes;
    poolShow.value = true;
  } catch (e) {
    notifyError(e, message.error);
  }
}
async function savePool() {
  if (!poolTenant.value) return;
  saving.value = true;
  try {
    await grantTenantPermissions(poolTenant.value.id, assigned.value);
    poolShow.value = false;
    message.success(t('租户权限池已更新'));
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
function remove(row: IamTenant) {
  dialog.warning({
    title: t('删除租户'),
    content: t('将删除“') + row.name + t('”及其员工、字典与任务。此操作无法撤销。'),
    positiveText: t('删除租户'),
    negativeText: t('取消'),
    onPositiveClick: async () => {
      try {
        await deleteTenant(row.id);
        await load();
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
const cols = computed<DataTableColumns<IamTenant>>(() => [
  { title: t('租户名称'), key: 'name', minWidth: 160 },
  { title: t('编码'), key: 'code', minWidth: 120 },
  {
    title: t('状态'),
    key: 'is_active',
    width: 90,
    render: (r) =>
      h(NTag, { type: r.is_active ? 'success' : 'default', bordered: false }, () =>
        r.is_active ? t('启用') : t('停用'),
      ),
  },
  {
    title: t('管理员'),
    key: 'tenant_admin_users',
    minWidth: 160,
    render: (r) => r.tenant_admin_users.map((u) => u.username).join('、') || '—',
  },
  {
    title: t('操作'),
    key: 'actions',
    width: 240,
    render: (r) =>
      h(NSpace, {}, () => [
        h(NButton, { text: true, onClick: () => edit(r) }, () => t('编辑')),
        h(NButton, { text: true, type: 'primary', onClick: () => pool(r) }, () => t('权限池')),
        h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () => t('删除')),
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('租户管理')">
    <ListPage
      :loading="loading"
      :error="error"
      @search="
        page = 1;
        load();
      "
      @reset="
        keyword = '';
        page = 1;
        load();
      "
    >
      <template #search
        ><n-input
          v-model:value="keyword"
          clearable
          :placeholder="t('搜索租户名称或编码')"
          @keyup.enter="
            page = 1;
            load();
          "
      /></template>
      <template #actions
        ><n-button type="primary" @click="edit()">{{ t('＋ 新建租户') }}</n-button></template
      >
      <template #table
        ><n-data-table
          flex-height
          :columns="cols"
          :data="pagedRows"
          :bordered="false"
          :scroll-x="780"
      /></template>
      <template #pagination
        ><span class="list-total">{{ t('common.total', { count: filtered.length }) }}</span
        ><n-pagination
          v-model:page="page"
          :item-count="filtered.length"
          :page-size="20"
          :page-slot="5"
      /></template>
    </ListPage>
  </section>
  <n-drawer v-model:show="show" width="min(520px, 100vw)"
    ><n-drawer-content :title="editing ? t('编辑租户') : t('新建租户')" closable
      ><n-form
        ><n-form-item :label="t('名称')"><n-input v-model:value="form.name" /></n-form-item
        ><n-form-item :label="t('编码')"><n-input v-model:value="form.code" /></n-form-item
        ><n-form-item :label="t('说明')"
          ><n-input v-model:value="form.note" type="textarea" /></n-form-item
        ><n-form-item v-if="editing" :label="t('启用')"
          ><n-switch v-model:value="form.is_active" /></n-form-item
        ><template v-if="!editing"
          ><n-divider>{{ t('初始管理员') }}</n-divider
          ><n-form-item :label="t('账号')"><n-input v-model:value="form.username" /></n-form-item
          ><n-form-item :label="t('姓名')"
            ><n-input v-model:value="form.display_name" /></n-form-item
          ><n-form-item :label="t('密码')"
            ><n-input
              v-model:value="form.password"
              type="password"
              show-password-on="click"
              :placeholder="t('至少 12 位')" /></n-form-item
          ><n-alert type="info">{{
            t('初始管理员拥有租户基础功能权限。创建后可通过权限池缩小可用范围。')
          }}</n-alert></template
        ></n-form
      ><template #footer
        ><n-button type="primary" :loading="saving" @click="save">{{
          t('保存租户')
        }}</n-button></template
      ></n-drawer-content
    ></n-drawer
  ><n-modal
    v-model:show="poolShow"
    preset="card"
    :title="poolTenant?.name + t(' · 权限池')"
    style="width: min(960px, 95vw)"
    ><PermissionTreeTransfer v-model="assigned" :permissions="permissions" /><template #footer
      ><n-space justify="end"
        ><n-button @click="poolShow = false">{{ t('取消') }}</n-button
        ><n-button type="primary" :loading="saving" @click="savePool">{{
          t('保存权限池')
        }}</n-button></n-space
      ></template
    ></n-modal
  >
</template>
