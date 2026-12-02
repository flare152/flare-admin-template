<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { localizedDateTime, t } from '@/i18n';

import ListPage from '@/components/ListPage/ListPage.vue';
import { ref, h, onMounted, computed } from 'vue';
import { NButton, NTag, useMessage, type DataTableColumns } from 'naive-ui';
import { listTenants, createTenant, updateTenant, type IamTenant } from '@/modules/iam/api';
import { useAuthStore } from '@/stores/auth';
const PAGE_SIZE = 20;
const message = useMessage(),
  auth = useAuthStore(),
  rows = ref<IamTenant[]>([]),
  keyword = ref(''),
  page = ref(1),
  loading = ref(false),
  saving = ref(false),
  show = ref(false),
  editing = ref<IamTenant | null>(null),
  error = ref('');
const blank = () => ({
  code: '',
  name: '',
  is_active: true,
  username: '',
  password: '',
  display_name: '',
  email: '',
});
const form = ref(blank());
/** One key per create form: a retried submission is deduplicated by the server. */
let idempotencyKey = '';
// The catalog list has no total; one extra page stays reachable while a page is full.
const itemCount = computed(
  () =>
    (page.value - 1) * PAGE_SIZE + rows.value.length + (rows.value.length === PAGE_SIZE ? 1 : 0),
);
async function load() {
  loading.value = true;
  error.value = '';
  try {
    rows.value = await listTenants({
      keyword: keyword.value.trim() || undefined,
      limit: PAGE_SIZE,
      offset: (page.value - 1) * PAGE_SIZE,
    });
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
function search() {
  page.value = 1;
  void load();
}
function edit(row?: IamTenant) {
  editing.value = row || null;
  form.value = row
    ? { ...blank(), code: row.code, name: row.name, is_active: row.is_active }
    : blank();
  idempotencyKey = row ? '' : crypto.randomUUID();
  show.value = true;
}
async function save() {
  const f = form.value;
  saving.value = true;
  try {
    if (editing.value)
      await updateTenant(editing.value.tenant_id, {
        revision: editing.value.revision,
        name: f.name.trim(),
        is_active: f.is_active,
      });
    else {
      if (!f.username.trim() || f.password.length < 12) {
        message.warning(t('tenant.adminRequired'));
        return;
      }
      await createTenant(
        {
          code: f.code.trim(),
          name: f.name.trim(),
          owner: {
            username: f.username.trim(),
            password: f.password,
            display_name: f.display_name.trim() || t('tenant.administrator'),
            email: f.email.trim() || null,
          },
        },
        idempotencyKey,
      );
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
const cols = computed<DataTableColumns<IamTenant>>(() => [
  { title: t('tenant.name'), key: 'name', minWidth: 160 },
  { title: t('common.code'), key: 'code', minWidth: 120 },
  { title: t('tenant.id'), key: 'tenant_id', minWidth: 140 },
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
    title: t('tenant.updatedAt'),
    key: 'updated_at',
    minWidth: 160,
    render: (r) => localizedDateTime(r.updated_at),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 100,
    render: (r) =>
      auth.hasButton('catalog:tenants:update')
        ? h(NButton, { text: true, onClick: () => edit(r) }, () => t('common.edit'))
        : '—',
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('tenant.title')">
    <ListPage
      :loading="loading"
      :error="error"
      @search="search"
      @reset="
        keyword = '';
        search();
      "
    >
      <template #search
        ><n-input
          v-model:value="keyword"
          clearable
          :placeholder="t('tenant.searchPlaceholder')"
          @keyup.enter="search"
      /></template>
      <template #actions
        ><n-button v-if="auth.hasButton('catalog:tenants:create')" type="primary" @click="edit()">{{
          t('tenant.createWithIcon')
        }}</n-button></template
      >
      <template #table
        ><n-data-table flex-height :columns="cols" :data="rows" :bordered="false" :scroll-x="780"
      /></template>
      <template #pagination
        ><n-pagination
          v-model:page="page"
          :item-count="itemCount"
          :page-size="PAGE_SIZE"
          :page-slot="5"
          @update:page="load"
      /></template>
    </ListPage>
  </section>
  <n-drawer v-model:show="show" width="min(520px, 100vw)"
    ><n-drawer-content :title="editing ? t('tenant.edit') : t('tenant.create')" closable
      ><n-form
        ><n-form-item :label="t('common.name')"><n-input v-model:value="form.name" /></n-form-item
        ><n-form-item :label="t('common.code')"
          ><n-input
            v-model:value="form.code"
            :disabled="!!editing"
            :placeholder="t('tenant.codePlaceholder')" /></n-form-item
        ><n-form-item v-if="editing" :label="t('common.enabled')"
          ><n-switch v-model:value="form.is_active" /></n-form-item
        ><template v-if="!editing"
          ><n-divider>{{ t('tenant.initialAdmin') }}</n-divider
          ><n-form-item :label="t('login.account')"
            ><n-input v-model:value="form.username" /></n-form-item
          ><n-form-item :label="t('tenant.adminName')"
            ><n-input v-model:value="form.display_name" /></n-form-item
          ><n-form-item :label="t('user.email')"
            ><n-input v-model:value="form.email" :placeholder="t('common.optional')" /></n-form-item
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
  >
</template>
