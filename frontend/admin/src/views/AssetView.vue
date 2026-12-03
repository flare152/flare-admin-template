<script setup lang="ts">
import { computed, h, onMounted } from 'vue';
import { t } from '@/i18n';
import {
  NButton,
  NTag,
  NGrid,
  NFormItemGi,
  NSpace,
  NInput,
  NInputNumber,
  NForm,
  NFormItem,
  NModal,
  NDataTable,
  NPagination,
  NEmpty,
  type DataTableColumns,
} from 'naive-ui';
import { dateTime } from '@/utils/format';
import ListPage from '@/components/ListPage/ListPage.vue';
import {
  assetStatusCode as statusCode,
  useAssets,
  type AssetRecord,
} from '@/viewmodels/examples/useAssets';
const title = computed(() => t('asset.title'));
const {
  rows,
  total,
  page,
  keyword,
  loading,
  error,
  show,
  saving,
  editing,
  form,
  status,
  statusOptions,
  statusLabel,
  canCreate,
  canUpdate,
  canDelete,
  load,
  search,
  edit,
  save,
  remove,
} = useAssets();
const columns = computed<DataTableColumns<AssetRecord>>(() => [
  {
    title: t('asset.code'),
    key: 'code',
    minWidth: 150,
    render: (row) => h('span', { class: 'mono' }, row.code),
  },
  { title: t('asset.name'), key: 'name', minWidth: 170 },
  { title: t('asset.location'), key: 'location', minWidth: 120 },
  { title: t('asset.custodian'), key: 'custodian', minWidth: 120 },
  { title: t('common.notes'), key: 'description', minWidth: 150, ellipsis: { tooltip: true } },
  { title: t('asset.quantity'), key: 'quantity', width: 80, align: 'right' },
  {
    title: t('common.status'),
    key: 'is_active',
    width: 85,
    render: (row) =>
      h(NTag, { size: 'small', bordered: false, type: row.is_active ? 'success' : 'default' }, () =>
        statusLabel(statusCode(row.is_active)),
      ),
  },
  {
    title: t('common.updatedAt'),
    key: 'updated_at',
    minWidth: 180,
    render: (row) => dateTime(row.updated_at),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    fixed: 'right',
    width: 120,
    render: (row) =>
      h(NSpace, {}, () => [
        canUpdate.value
          ? h(NButton, { text: true, type: 'primary', onClick: () => edit(row) }, () =>
              t('common.edit'),
            )
          : null,
        canDelete.value
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(row) }, () =>
              t('common.delete'),
            )
          : null,
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <ListPage
    :aria-label="title"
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
        :placeholder="t('asset.searchPlaceholder')"
        :aria-label="t('asset.search')"
        clearable
        @keyup.enter="search"
    /></template>
    <template #search-actions
      ><n-button type="primary" :loading="loading" @click="search">{{
        t('common.search')
      }}</n-button
      ><n-button
        @click="
          keyword = '';
          search();
        "
        >{{ t('common.reset') }}</n-button
      ><n-button quaternary :disabled="loading" @click="load">{{
        t('common.refresh')
      }}</n-button></template
    >
    <template #actions
      ><n-button v-if="canCreate" type="primary" @click="edit()">{{
        t('asset.create')
      }}</n-button></template
    >
    <template #table
      ><n-data-table
        :columns="columns"
        :data="rows"
        flex-height
        :scroll-x="1275"
        :bordered="false"
        :row-key="(row) => row.id"
        ><template #empty><n-empty :description="t('asset.empty')" /></template></n-data-table
    ></template>
    <template #pagination
      ><span class="list-total">{{ t('common.total', { count: total }) }}</span
      ><n-pagination
        v-model:page="page"
        :item-count="total"
        :page-size="20"
        :page-slot="5"
        @update:page="load"
    /></template>
  </ListPage>
  <n-modal
    v-model:show="show"
    preset="card"
    :title="editing ? t('asset.edit') : t('asset.create')"
    :mask-closable="!saving"
    :closable="!saving"
    :close-on-esc="!saving"
    style="width: min(600px, 94vw)"
  >
    <n-form label-placement="top" :disabled="saving" @submit.prevent="save">
      <n-grid cols="1 480:2" :x-gap="16">
        <n-form-item-gi :label="t('asset.code')" required
          ><n-input
            v-model:value="form.code"
            maxlength="64"
            :placeholder="t('asset.codePlaceholder')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('asset.name')" required
          ><n-input
            v-model:value="form.name"
            maxlength="128"
            :placeholder="t('asset.namePlaceholder')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('asset.location')"
          ><n-input
            v-model:value="form.location"
            maxlength="128"
            :placeholder="t('asset.locationPlaceholder')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('asset.custodian')"
          ><n-input
            v-model:value="form.custodian"
            maxlength="64"
            :placeholder="t('asset.custodianPlaceholder')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('asset.quantity')" required
          ><n-input-number
            :value="form.quantity"
            @update:value="(v) => (form.quantity = v ?? 0)"
            :min="0"
            :max="2147483647"
            :precision="0"
            style="width: 100%"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('common.status')" required>
          <n-select
            v-if="show"
            v-model:value="status"
            :options="statusOptions"
            :placeholder="t('asset.statusPlaceholder')"
            :disabled="saving"
          />
        </n-form-item-gi>
      </n-grid>
      <n-form-item :label="t('common.notes')"
        ><n-input
          v-model:value="form.description"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
          maxlength="500"
          show-count
          :placeholder="t('asset.notesPlaceholder')"
      /></n-form-item>
      <n-space justify="end"
        ><n-button :disabled="saving" @click="show = false">{{ t('common.cancel') }}</n-button
        ><n-button type="primary" attr-type="submit" :loading="saving">{{
          t('common.save')
        }}</n-button></n-space
      >
    </n-form></n-modal
  >
</template>
