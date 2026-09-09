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
        throw new Error(t('tenant.adminRequired'));
      await createTenant({
        ...b,
        initial_admin: {
          username: form.value.username,
          password: form.value.password,
          display_name: form.value.display_name || t('tenant.administrator'),
        },
      });
    }
    show.value = false;
    message.success(t('tenant.saved'));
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
    message.success(t('tenant.permissionsSaved'));
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
function remove(row: IamTenant) {
  dialog.warning({
    title: t('tenant.deleteTitle'),
    content: t('tenant.deleteConfirmation', { name: row.name }),
    positiveText: t('tenant.deleteTitle'),
    negativeText: t('common.cancel'),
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
  { title: t('tenant.name'), key: 'name', minWidth: 160 },
  { title: t('common.code'), key: 'code', minWidth: 120 },
  {
    title: t('common.status'),
    key: 'is_active',
    width: 90,
    render: (r) =>
      h(NTag, { type: r.is_active ? 'success' : 'default', bordered: false }, () =>
        r.is_active ? t('common.enabled') : t('common.disabled'),
      ),
  },
  {
    title: t('tenant.admin'),
    key: 'tenant_admin_users',
    minWidth: 160,
    render: (r) => r.tenant_admin_users.map((u) => u.username).join('、') || '—',
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 240,
    render: (r) =>
      h(NSpace, {}, () => [
        h(NButton, { text: true, onClick: () => edit(r) }, () => t('common.edit')),
        h(NButton, { text: true, type: 'primary', onClick: () => pool(r) }, () =>
          t('tenant.permissionPool'),
        ),
        h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () =>
          t('common.delete'),
        ),
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('tenant.title')">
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
          :placeholder="t('tenant.searchPlaceholder')"
          @keyup.enter="
            page = 1;
            load();
          "
      /></template>
      <template #actions
        ><n-button type="primary" @click="edit()">{{
          t('tenant.createWithIcon')
        }}</n-button></template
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
    ><n-drawer-content :title="editing ? t('tenant.edit') : t('tenant.create')" closable
      ><n-form
        ><n-form-item :label="t('common.name')"><n-input v-model:value="form.name" /></n-form-item
        ><n-form-item :label="t('common.code')"><n-input v-model:value="form.code" /></n-form-item
        ><n-form-item :label="t('dictionary.description')"
          ><n-input v-model:value="form.note" type="textarea" /></n-form-item
        ><n-form-item v-if="editing" :label="t('common.enabled')"
          ><n-switch v-model:value="form.is_active" /></n-form-item
        ><template v-if="!editing"
          ><n-divider>{{ t('tenant.initialAdmin') }}</n-divider
          ><n-form-item :label="t('login.account')"
            ><n-input v-model:value="form.username" /></n-form-item
          ><n-form-item :label="t('tenant.adminName')"
            ><n-input v-model:value="form.display_name" /></n-form-item
          ><n-form-item :label="t('login.password')"
            ><n-input
              v-model:value="form.password"
              type="password"
              show-password-on="click"
              :placeholder="t('tenant.passwordPlaceholder')" /></n-form-item
          ><n-alert type="info">{{ t('tenant.adminHelp') }}</n-alert></template
        ></n-form
      ><template #footer
        ><n-button type="primary" :loading="saving" @click="save">{{
          t('tenant.save')
        }}</n-button></template
      ></n-drawer-content
    ></n-drawer
  ><n-modal
    v-model:show="poolShow"
    preset="card"
    :title="t('tenant.permissionPoolTitle', { name: poolTenant?.name ?? '' })"
    style="width: min(960px, 95vw)"
    ><PermissionTreeTransfer v-model="assigned" :permissions="permissions" /><template #footer
      ><n-space justify="end"
        ><n-button @click="poolShow = false">{{ t('common.cancel') }}</n-button
        ><n-button type="primary" :loading="saving" @click="savePool">{{
          t('tenant.savePermissionPool')
        }}</n-button></n-space
      ></template
    ></n-modal
  >
</template>
