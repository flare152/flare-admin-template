<script setup lang="ts">
import { computed, h, onMounted } from 'vue';
import { t } from '@/i18n';
import { NButton, NSpace, NTag, type DataTableColumns } from 'naive-ui';
import ListPage from '@/components/ListPage/ListPage.vue';
import { dateTime } from '@/utils/format';
import {
  NOTICE_PAGE_SIZE as PAGE_SIZE,
  noticeLevelTag as levelTag,
  useNotices,
  type Notice,
} from '@/viewmodels/system/useNotices';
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
  canWrite,
  levels,
  load,
  search,
  edit,
  save,
  remove,
} = useNotices();
const columns = computed<DataTableColumns<Notice>>(() => [
  { title: t('notice.titleField'), key: 'title', minWidth: 180, ellipsis: { tooltip: true } },
  {
    title: t('notice.levelField'),
    key: 'level',
    width: 100,
    render: (r) =>
      h(NTag, { type: levelTag(r.level), bordered: false }, () => t(`notice.level.${r.level}`)),
  },
  {
    title: t('notice.audience'),
    key: 'audience',
    width: 140,
    render: (r) =>
      r.audience === '*'
        ? t('notice.everyone')
        : t('notice.employees', { count: r.audience.length }),
  },
  {
    title: t('notice.startsAt'),
    key: 'starts_at',
    width: 170,
    render: (r) => dateTime(r.starts_at ?? 0),
  },
  {
    title: t('notice.endsAt'),
    key: 'ends_at',
    width: 170,
    render: (r) => dateTime(r.ends_at ?? 0),
  },
  {
    title: t('common.status'),
    key: 'is_active',
    width: 90,
    render: (r) => (r.is_active ? t('common.enabled') : t('common.disabled')),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 140,
    render: (r) =>
      canWrite.value
        ? h(NSpace, { size: 8 }, () => [
            h(NButton, { text: true, type: 'primary', onClick: () => edit(r) }, () =>
              t('common.edit'),
            ),
            h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () =>
              t('common.delete'),
            ),
          ])
        : '—',
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('notice.title')">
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
          :placeholder="t('notice.searchPlaceholder')"
          @keyup.enter="search"
      /></template>
      <template #actions
        ><n-button v-if="canWrite" type="primary" @click="edit()">{{
          t('notice.create')
        }}</n-button></template
      >
      <template #table
        ><n-data-table
          flex-height
          :columns="columns"
          :data="rows"
          :bordered="false"
          :scroll-x="900"
      /></template>
      <template #pagination
        ><span class="list-total">{{ t('common.total', { count: total }) }}</span
        ><n-pagination
          v-model:page="page"
          :item-count="total"
          :page-size="PAGE_SIZE"
          :page-slot="5"
          @update:page="load"
      /></template>
    </ListPage>
  </section>
  <n-modal
    v-model:show="show"
    preset="card"
    :title="editing ? t('notice.edit') : t('notice.create')"
    style="width: min(640px, 95vw)"
    ><n-form label-placement="top"
      ><n-form-item :label="t('notice.titleField')"
        ><n-input v-model:value="form.title" :maxlength="120" show-count /></n-form-item
      ><n-form-item :label="t('notice.body')"
        ><n-input
          v-model:value="form.body"
          type="textarea"
          :maxlength="4000"
          :autosize="{ minRows: 3, maxRows: 8 }" /></n-form-item
      ><n-form-item :label="t('notice.levelField')"
        ><n-select v-model:value="form.level" :options="levels" /></n-form-item
      ><n-form-item :label="t('notice.audience')"
        ><n-input v-model:value="form.audience" :placeholder="t('notice.audiencePlaceholder')"
      /></n-form-item>
      <n-grid :cols="2" :x-gap="12"
        ><n-form-item-gi :label="t('notice.startsAt')"
          ><n-date-picker
            v-model:value="form.starts_at"
            type="datetime"
            clearable /></n-form-item-gi
        ><n-form-item-gi :label="t('notice.endsAt')"
          ><n-date-picker v-model:value="form.ends_at" type="datetime" clearable /></n-form-item-gi
      ></n-grid>
      <n-form-item :label="t('common.enabled')"
        ><n-switch v-model:value="form.is_active" /></n-form-item
    ></n-form>
    <template #footer
      ><n-space justify="end"
        ><n-button @click="show = false">{{ t('common.cancel') }}</n-button
        ><n-button type="primary" :loading="saving" @click="save">{{
          t('common.save')
        }}</n-button></n-space
      ></template
    ></n-modal
  >
</template>
