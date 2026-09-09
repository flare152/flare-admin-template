<script setup lang="ts">
import { errorMessage } from '@/api/errors';
import { computed } from 'vue';

import { t } from '@/i18n';

import ListPage from '@/components/ListPage/ListPage.vue';
import { ref, h, onMounted } from 'vue';
import { NTag, type DataTableColumns } from 'naive-ui';
import { systemGet, dateTime, type OperationLog, type Page } from '@/api/system';
const rows = ref<OperationLog[]>([]),
  total = ref(0),
  page = ref(1),
  keyword = ref(''),
  busy = ref(false),
  error = ref('');
async function load() {
  busy.value = true;
  error.value = '';
  try {
    const p = await systemGet<Page<OperationLog>>('/operation-logs', {
      page: page.value,
      keyword: keyword.value,
    });
    rows.value = p.items;
    total.value = p.total;
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}
const cols = computed<DataTableColumns<OperationLog>>(() => [
  { title: t('操作时间'), key: 'created_at', width: 185, render: (r) => dateTime(r.created_at) },
  { title: t('操作人'), key: 'actor_name', width: 120 },
  { title: t('方法'), key: 'method', width: 90 },
  { title: t('操作资源'), key: 'path', minWidth: 260, ellipsis: { tooltip: true } },
  {
    title: t('结果'),
    key: 'status',
    width: 100,
    render: (r) =>
      h(
        NTag,
        {
          bordered: false,
          size: 'small',
          type: r.status === 0 ? 'warning' : r.status < 400 ? 'success' : 'error',
        },
        () => (r.status === 0 ? t('待确认') : String(r.status)),
      ),
  },
  { title: t('耗时'), key: 'duration_ms', width: 90, render: (r) => r.duration_ms + ' ms' },
  { title: t('请求编号'), key: 'request_id', minWidth: 240, ellipsis: { tooltip: true } },
  { title: t('来源 IP'), key: 'ip', width: 140 },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('操作日志')">
    <ListPage
      :loading="busy"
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
          :placeholder="t('搜索操作人、资源路径或请求编号')"
          :aria-label="t('搜索操作人、资源路径或请求编号')"
          @keyup.enter="
            page = 1;
            load();
          "
      /></template>
      <template #search-actions
        ><n-button
          type="primary"
          :loading="busy"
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

      <template #table
        ><n-data-table flex-height :columns="cols" :data="rows" :bordered="false" :scroll-x="1240"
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
</template>
