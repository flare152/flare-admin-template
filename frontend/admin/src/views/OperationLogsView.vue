<script setup lang="ts">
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
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
const cols: DataTableColumns<OperationLog> = [
  { title: '操作时间', key: 'created_at', width: 185, render: (r) => dateTime(r.created_at) },
  { title: '操作人', key: 'actor_name', width: 120 },
  { title: '方法', key: 'method', width: 90 },
  { title: '操作资源', key: 'path', minWidth: 260, ellipsis: { tooltip: true } },
  {
    title: '结果',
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
        () => (r.status === 0 ? '待确认' : String(r.status)),
      ),
  },
  { title: '耗时', key: 'duration_ms', width: 90, render: (r) => r.duration_ms + ' ms' },
  { title: '请求编号', key: 'request_id', minWidth: 240, ellipsis: { tooltip: true } },
  { title: '来源 IP', key: 'ip', width: 140 },
];
onMounted(load);
</script>
<template>
  <section class="page">
    <header class="page-heading">
      <div>
        <h1>操作日志</h1>
        <p>追溯管理操作、执行结果和请求编号。记录只读。</p>
      </div>
      <n-button @click="load" :loading="busy">刷新记录</n-button>
    </header>
    <n-alert v-if="error" type="error">{{ error }}</n-alert>
    <div class="panel">
      <div class="toolbar">
        <n-input
          v-model:value="keyword"
          clearable
          placeholder="搜索操作人、资源路径或请求编号"
          style="max-width: 420px"
          @keyup.enter="
            page = 1;
            load();
          "
        /><n-button
          @click="
            page = 1;
            load();
          "
          >查询</n-button
        >
      </div>
      <div class="table-pad">
        <n-data-table
          :columns="cols"
          :data="rows"
          :loading="busy"
          :bordered="false"
          :scroll-x="1240"
        />
      </div>
      <div class="pagination">
        <n-pagination v-model:page="page" :item-count="total" :page-size="20" @update:page="load" />
      </div>
    </div>
  </section>
</template>
