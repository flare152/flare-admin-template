<script setup lang="ts">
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
const title = computed(() => t('资产管理')),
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
    if (current === request) error.value = e instanceof Error ? e.message : t('请求失败，请重试');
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
    message.warning(t('请填写资产编码与名称'));
    return;
  }
  if (form.value.quantity < 0) {
    message.warning(t('资产数量不能为负数'));
    return;
  }
  if (
    statusLoading.value ||
    statusError.value ||
    (status.value !== 'enabled' && status.value !== 'disabled') ||
    !statusOptions.value.some((option) => option.value === status.value)
  ) {
    message.warning(t('请从通用状态字典选择有效状态；字典值应为 enabled 或 disabled'));
    return;
  }
  form.value.is_active = status.value === 'enabled';
  saving.value = true;
  try {
    await saveAsset(form.value, editing.value);
    show.value = false;
    message.success(t('保存成功'));
    await load();
  } catch (e) {
    message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
  } finally {
    saving.value = false;
  }
}
function remove(row: AssetRecord) {
  dialog.warning({
    title: t('删除资产'),
    content: t('common.deleteNamed', { name: row.name }),
    positiveText: t('删除'),
    negativeText: t('取消'),
    onPositiveClick: async () => {
      try {
        await deleteAsset(row);
        if (rows.value.length === 1 && page.value > 1) page.value--;
        await load();
        message.success(t('已删除'));
      } catch (e) {
        message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
        return false;
      }
    },
  });
}
const columns = computed<DataTableColumns<AssetRecord>>(() => [
  {
    title: t('资产编码'),
    key: 'code',
    minWidth: 150,
    render: (row) => h('span', { class: 'mono' }, row.code),
  },
  { title: t('资产名称'), key: 'name', minWidth: 170 },
  { title: t('存放位置'), key: 'location', minWidth: 120 },
  { title: t('保管人'), key: 'custodian', minWidth: 120 },
  { title: t('备注'), key: 'description', minWidth: 150, ellipsis: { tooltip: true } },
  { title: t('数量'), key: 'quantity', width: 80, align: 'right' },
  {
    title: t('状态'),
    key: 'is_active',
    width: 85,
    render: (row) =>
      h(NTag, { size: 'small', bordered: false, type: row.is_active ? 'success' : 'default' }, () =>
        statusLabel(statusCode(row.is_active)),
      ),
  },
  {
    title: t('更新时间'),
    key: 'updated_at',
    minWidth: 180,
    render: (row) => dateTime(row.updated_at),
  },
  {
    title: t('操作'),
    key: 'actions',
    fixed: 'right',
    width: 120,
    render: (row) =>
      h(NSpace, {}, () => [
        auth.hasButton('admin:assets:update')
          ? h(NButton, { text: true, type: 'primary', onClick: () => edit(row) }, () => t('编辑'))
          : null,
        auth.hasButton('admin:assets:delete')
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(row) }, () => t('删除'))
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
    :error="
      error || (statusError ? t('状态字典加载失败：{p0}，请点击刷新重试', { p0: statusError }) : '')
    "
    @search="search"
    @reset="
      keyword = '';
      search();
    "
  >
    <template #search
      ><n-input
        v-model:value="keyword"
        :placeholder="t('搜索资产编码或名称')"
        :aria-label="t('搜索资产')"
        clearable
        @keyup.enter="search"
    /></template>
    <template #search-actions
      ><n-button type="primary" :loading="loading" @click="search">{{ t('查询') }}</n-button
      ><n-button
        @click="
          keyword = '';
          search();
        "
        >{{ t('重置') }}</n-button
      ><n-button quaternary :disabled="loading" @click="refresh">{{
        t('刷新')
      }}</n-button></template
    >
    <template #actions
      ><n-button v-if="auth.hasButton('admin:assets:create')" type="primary" @click="edit()">{{
        t('新增资产')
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
        ><template #empty
          ><n-empty
            :description="t('暂无匹配资产，请调整查询条件或新增资产')" /></template></n-data-table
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
    :title="editing ? t('编辑资产') : t('新增资产')"
    :mask-closable="!saving"
    :closable="!saving"
    :close-on-esc="!saving"
    style="width: min(600px, 94vw)"
  >
    <n-form label-placement="top" :disabled="saving" @submit.prevent="save">
      <n-grid cols="1 480:2" :x-gap="16">
        <n-form-item-gi :label="t('资产编码')" required
          ><n-input v-model:value="form.code" maxlength="64" :placeholder="t('如 LAPTOP-001')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('资产名称')" required
          ><n-input v-model:value="form.name" maxlength="128" :placeholder="t('如 办公笔记本电脑')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('存放位置')"
          ><n-input
            v-model:value="form.location"
            maxlength="128"
            :placeholder="t('如 总部 · 设备室')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('保管人')"
          ><n-input
            v-model:value="form.custodian"
            maxlength="64"
            :placeholder="t('姓名或负责部门')"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('数量')" required
          ><n-input-number
            :value="form.quantity"
            @update:value="(v) => (form.quantity = v ?? 0)"
            :min="0"
            :max="2147483647"
            :precision="0"
            style="width: 100%"
        /></n-form-item-gi>
        <n-form-item-gi :label="t('状态')" required>
          <DictionarySelect
            v-if="show"
            v-model:value="status"
            dictionary-code="common_status"
            :placeholder="t('请选择资产状态')"
            :clearable="false"
            :disabled="saving"
          />
        </n-form-item-gi>
      </n-grid>
      <n-form-item :label="t('备注')"
        ><n-input
          v-model:value="form.description"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
          maxlength="500"
          show-count
          :placeholder="t('补充用途、型号等信息')"
      /></n-form-item>
      <n-space justify="end"
        ><n-button :disabled="saving" @click="show = false">{{ t('取消') }}</n-button
        ><n-button type="primary" attr-type="submit" :loading="saving">{{
          t('保存')
        }}</n-button></n-space
      >
    </n-form></n-modal
  >
</template>
