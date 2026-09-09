<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { computed } from 'vue';

import { t } from '@/i18n';

import { ref, h, onMounted } from 'vue';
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
  useMessage,
  useDialog,
  type DataTableColumns,
} from 'naive-ui';
import { dateTime } from '@/api/system';
import DictionarySelect from '@/components/DictionarySelect.vue';
import { useDictionary } from '@/composables/useDictionary';
import ListPage from '@/components/ListPage/ListPage.vue';
import { useAuthStore } from '@/stores/auth';
import { listAsset, saveAsset, deleteAsset, type AssetInput, type AssetRecord } from '@/api/asset';
const title = computed(() => t('asset.title')),
  auth = useAuthStore(),
  message = useMessage(),
  dialog = useDialog();
const rows = ref<AssetRecord[]>([]),
  total = ref(0),
  page = ref(1),
  keyword = ref(''),
  loading = ref(false),
  error = ref(''),
  show = ref(false),
  saving = ref(false),
  editing = ref<AssetRecord>();
const empty = (): AssetInput => ({
  code: '',
  name: '',
  location: '',
  custodian: '',
  description: '',
  quantity: 1,
  is_active: true,
});
const form = ref<AssetInput>(empty());
const status = ref<string | string[] | null>('enabled');
const {
  options: statusOptions,
  loading: statusLoading,
  error: statusError,
  reload: reloadStatus,
  labelOf: statusLabel,
} = useDictionary('common_status');
const statusCode = (active: boolean) => (active ? 'enabled' : 'disabled');
async function refresh() {
  await Promise.all([load(), reloadStatus()]);
}
let request = 0;
async function load() {
  const current = ++request;
  loading.value = true;
  error.value = '';
  try {
    const result = await listAsset(page.value, keyword.value);
    if (current === request) {
      rows.value = result.items;
      total.value = result.total;
    }
  } catch (e) {
    if (current === request) error.value = errorMessage(e);
  } finally {
    if (current === request) loading.value = false;
  }
}
function search() {
  page.value = 1;
  void load();
}
function edit(row?: AssetRecord) {
  editing.value = row;
  form.value = row
    ? {
        code: row.code,
        name: row.name,
        location: row.location,
        custodian: row.custodian,
        description: row.description,
        quantity: row.quantity,
        is_active: row.is_active,
      }
    : empty();
  status.value = statusCode(form.value.is_active);
  void reloadStatus();
  show.value = true;
}
async function save() {
  if (saving.value) return;
  if (!form.value.code.trim() || !form.value.name.trim()) {
    message.warning(t('asset.required'));
    return;
  }
  if (form.value.quantity < 0) {
    message.warning(t('asset.quantityInvalid'));
    return;
  }
  if (
    statusLoading.value ||
    statusError.value ||
    (status.value !== 'enabled' && status.value !== 'disabled') ||
    !statusOptions.value.some((option) => option.value === status.value)
  ) {
    message.warning(t('asset.statusInvalid'));
    return;
  }
  form.value.is_active = status.value === 'enabled';
  saving.value = true;
  try {
    await saveAsset(form.value, editing.value);
    show.value = false;
    message.success(t('common.savedSuccess'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
function remove(row: AssetRecord) {
  dialog.warning({
    title: t('asset.deleteTitle'),
    content: t('common.deleteNamed', { name: row.name }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await deleteAsset(row);
        if (rows.value.length === 1 && page.value > 1) page.value--;
        await load();
        message.success(t('common.deleted'));
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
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
        auth.hasButton('admin:assets:update')
          ? h(NButton, { text: true, type: 'primary', onClick: () => edit(row) }, () =>
              t('common.edit'),
            )
          : null,
        auth.hasButton('admin:assets:delete')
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
    :error="error || (statusError ? t('asset.statusLoadFailed', { p0: statusError }) : '')"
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
      ><n-button quaternary :disabled="loading" @click="refresh">{{
        t('common.refresh')
      }}</n-button></template
    >
    <template #actions
      ><n-button v-if="auth.hasButton('admin:assets:create')" type="primary" @click="edit()">{{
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
          <DictionarySelect
            v-if="show"
            v-model:value="status"
            dictionary-code="common_status"
            :placeholder="t('asset.statusPlaceholder')"
            :clearable="false"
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
