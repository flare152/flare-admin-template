<script setup lang="ts">
import { localizedDateTime, t } from '@/i18n';
import ListPage from '@/components/ListPage/ListPage.vue';
import { h, onMounted, computed } from 'vue';
import { NButton, NTag, type DataTableColumns } from 'naive-ui';
import {
  TENANT_PAGE_SIZE as PAGE_SIZE,
  useTenants,
  type IamTenant,
} from '@/viewmodels/rbac/useTenants';
const {
  rows,
  keyword,
  page,
  loading,
  saving,
  show,
  editing,
  error,
  form,
  canCreate,
  canUpdate,
  itemCount,
  load,
  search,
  edit,
  save,
} = useTenants();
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
      canUpdate.value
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
        ><n-button v-if="canCreate" type="primary" @click="edit()">{{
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
