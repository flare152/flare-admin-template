<script setup lang="ts">
import { computed, h, onMounted, ref } from 'vue';
import { t } from '@/i18n';
import ListPage from '@/components/ListPage/ListPage.vue';
import { NButton, NSpace, type DataTableColumns } from 'naive-ui';
import { dateTime } from '@/utils/format';
import { useFiles, type StoredFile } from '@/viewmodels/system/useFiles';
const {
  rows,
  page,
  total,
  keyword,
  loading,
  uploading,
  progress,
  error,
  show,
  name,
  saving,
  downloading,
  canUpload,
  canDownload,
  canUpdate,
  canDelete,
  load,
  upload,
  download,
  rename,
  save,
  remove,
} = useFiles();
const picker = ref<HTMLInputElement>();
function size(n: number) {
  return n >= 1048576
    ? (n / 1048576).toFixed(2) + ' MB'
    : n >= 1024
      ? (n / 1024).toFixed(1) + ' KB'
      : n + ' B';
}
const cols = computed<DataTableColumns<StoredFile>>(() => [
  { title: t('file.name'), key: 'name', minWidth: 220, ellipsis: { tooltip: true } },
  { title: t('file.size'), key: 'size_bytes', width: 110, render: (r) => size(r.size_bytes) },
  {
    title: 'SHA-256',
    key: 'sha256',
    width: 170,
    ellipsis: { tooltip: true },
    render: (r) => h('span', { class: 'mono', title: r.sha256 }, r.sha256),
  },
  {
    title: t('file.uploadedAt'),
    key: 'created_at',
    minWidth: 180,
    render: (r) => dateTime(r.created_at),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 210,
    render: (r) =>
      h(NSpace, {}, () => [
        canDownload.value
          ? h(
              NButton,
              {
                text: true,
                type: 'primary',
                loading: downloading.value === r.id,
                onClick: () => download(r),
              },
              () => t('file.download'),
            )
          : null,
        canUpdate.value
          ? h(NButton, { text: true, onClick: () => rename(r) }, () => t('file.rename'))
          : null,
        canDelete.value
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () =>
              t('common.delete'),
            )
          : null,
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('file.title')">
    <input
      ref="picker"
      type="file"
      style="display: none"
      :aria-label="t('file.uploadLabel')"
      @change="upload($event.target as HTMLInputElement)"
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
          :placeholder="t('file.searchPlaceholder')"
          :aria-label="t('file.searchPlaceholder')"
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
          >{{ t('common.search') }}</n-button
        ><n-button
          @click="
            keyword = '';
            page = 1;
            load();
          "
          >{{ t('common.reset') }}</n-button
        ><n-button quaternary @click="load">{{ t('common.refresh') }}</n-button></template
      >
      <template #actions
        ><n-button v-if="canUpload" type="primary" :loading="uploading" @click="picker?.click()">{{
          uploading ? t('file.uploading') + progress + '%' : t('file.upload')
        }}</n-button></template
      >
      <template #table
        ><n-data-table flex-height :columns="cols" :data="rows" :bordered="false" :scroll-x="890"
          ><template #empty><n-empty :description="t('file.empty')" /></template></n-data-table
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
    :title="t('file.renameTitle')"
    style="width: min(460px, 92vw)"
    ><n-form @submit.prevent="save"
      ><n-form-item :label="t('file.name')"
        ><n-input
          v-model:value="name"
          maxlength="180"
          :placeholder="t('file.namePlaceholder')" /></n-form-item
      ><n-space justify="end"
        ><n-button @click="show = false">{{ t('common.cancel') }}</n-button
        ><n-button type="primary" attr-type="submit" :loading="saving">{{
          t('file.saveName')
        }}</n-button></n-space
      ></n-form
    ></n-modal
  >
</template>
