<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { computed } from 'vue';

import { t } from '@/i18n';

import ListPage from '@/components/ListPage/ListPage.vue';
import { ref, h, onMounted } from 'vue';
import { NButton, NSpace, useMessage, useDialog, type DataTableColumns } from 'naive-ui';
import { http, unwrap, type ApiResponse } from '@/api/http';
import { systemGet, systemSave, systemDelete, dateTime, type Page } from '@/api/system';
import { useAuthStore } from '@/stores/auth';
interface Asset {
  id: string;
  name: string;
  size_bytes: number;
  sha256: string;
  created_at: number;
  created_by: string;
}
const auth = useAuthStore(),
  message = useMessage(),
  dialog = useDialog();
const rows = ref<Asset[]>([]),
  page = ref(1),
  total = ref(0),
  keyword = ref(''),
  loading = ref(false),
  uploading = ref(false),
  progress = ref(0),
  error = ref(''),
  show = ref(false),
  name = ref(''),
  editing = ref(''),
  saving = ref(false),
  picker = ref<HTMLInputElement>();
const downloading = ref('');
async function load() {
  loading.value = true;
  error.value = '';
  try {
    const data = await systemGet<Page<Asset>>('/files', {
      page: page.value,
      keyword: keyword.value,
    });
    rows.value = data.items;
    total.value = data.total;
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
async function upload(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  if (file.size === 0 || file.size > 10 * 1024 * 1024) {
    message.warning(t('请选择 1 字节至 10 MB 的文件'));
    input.value = '';
    return;
  }
  uploading.value = true;
  progress.value = 0;
  try {
    const form = new FormData();
    form.append('file', file);
    await unwrap(
      http.post<ApiResponse<Asset>>('/api/v1/admin/system/files', form, {
        headers: { 'Content-Type': undefined },
        onUploadProgress: (e) => {
          progress.value = Math.round((e.loaded / (e.total || file.size)) * 100);
        },
      }),
    );
    message.success(t('文件已上传'));
    page.value = 1;
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    uploading.value = false;
    input.value = '';
  }
}
async function download(row: Asset) {
  downloading.value = row.id;
  try {
    const response = await http.get('/api/v1/admin/system/files/' + row.id + '/download', {
      responseType: 'blob',
    });
    const url = URL.createObjectURL(response.data);
    const a = document.createElement('a');
    a.href = url;
    a.download = row.name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    downloading.value = '';
  }
}
function rename(row: Asset) {
  editing.value = row.id;
  name.value = row.name;
  show.value = true;
}
async function save() {
  saving.value = true;
  try {
    await systemSave('/files', { name: name.value }, editing.value);
    show.value = false;
    message.success(t('文件已重命名'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
function remove(row: Asset) {
  dialog.warning({
    title: t('删除文件'),
    content: t('删除“') + row.name + t('”？文件内容将同时删除。'),
    positiveText: t('删除'),
    negativeText: t('取消'),
    onPositiveClick: async () => {
      try {
        await systemDelete('/files', row.id);
        message.success(t('文件已删除'));
        await load();
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
function size(n: number) {
  return n >= 1048576
    ? (n / 1048576).toFixed(2) + ' MB'
    : n >= 1024
      ? (n / 1024).toFixed(1) + ' KB'
      : n + ' B';
}
const cols = computed<DataTableColumns<Asset>>(() => [
  { title: t('文件名称'), key: 'name', minWidth: 220, ellipsis: { tooltip: true } },
  { title: t('大小'), key: 'size_bytes', width: 110, render: (r) => size(r.size_bytes) },
  {
    title: 'SHA-256',
    key: 'sha256',
    width: 170,
    ellipsis: { tooltip: true },
    render: (r) => h('span', { class: 'mono', title: r.sha256 }, r.sha256),
  },
  { title: t('上传时间'), key: 'created_at', minWidth: 180, render: (r) => dateTime(r.created_at) },
  {
    title: t('操作'),
    key: 'actions',
    width: 210,
    render: (r) =>
      h(NSpace, {}, () => [
        auth.hasButton('admin:files:download')
          ? h(
              NButton,
              {
                text: true,
                type: 'primary',
                loading: downloading.value === r.id,
                onClick: () => download(r),
              },
              () => t('下载'),
            )
          : null,
        auth.hasButton('admin:files:update')
          ? h(NButton, { text: true, onClick: () => rename(r) }, () => t('重命名'))
          : null,
        auth.hasButton('admin:files:delete')
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () => t('删除'))
          : null,
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('文件管理')">
    <input
      ref="picker"
      type="file"
      style="display: none"
      :aria-label="t('选择上传文件')"
      @change="upload"
    />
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
          :placeholder="t('搜索文件名称')"
          :aria-label="t('搜索文件名称')"
          @keyup.enter="
            page = 1;
            load();
          "
      /></template>
      <template #search-actions
        ><n-button
          type="primary"
          :loading="loading"
          @click="
            page = 1;
            load();
          "
          >{{ t('查询') }}</n-button
        ><n-button
          @click="
            keyword = '';
            page = 1;
            load();
          "
          >{{ t('重置') }}</n-button
        ><n-button quaternary @click="load">{{ t('刷新') }}</n-button></template
      >
      <template #actions
        ><n-button
          v-if="auth.hasButton('admin:files:upload')"
          type="primary"
          :loading="uploading"
          @click="picker?.click()"
          >{{ uploading ? t('上传中 ') + progress + '%' : t('＋ 上传文件') }}</n-button
        ></template
      >
      <template #table
        ><n-data-table flex-height :columns="cols" :data="rows" :bordered="false" :scroll-x="890"
          ><template #empty><n-empty :description="t('暂无记录')" /></template></n-data-table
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
  </section>
  <n-modal
    v-model:show="show"
    preset="card"
    :title="t('重命名文件')"
    style="width: min(460px, 92vw)"
    ><n-form @submit.prevent="save"
      ><n-form-item :label="t('文件名称')"
        ><n-input
          v-model:value="name"
          maxlength="180"
          :placeholder="t('请输入文件名，保留所需扩展名')" /></n-form-item
      ><n-space justify="end"
        ><n-button @click="show = false">{{ t('取消') }}</n-button
        ><n-button type="primary" attr-type="submit" :loading="saving">{{
          t('保存名称')
        }}</n-button></n-space
      ></n-form
    ></n-modal
  >
</template>
