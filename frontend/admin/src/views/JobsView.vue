<script setup lang="ts">
import { ref, h, onMounted, onUnmounted } from 'vue';
import { NButton, NTag, NSpace, useMessage, useDialog, type DataTableColumns } from 'naive-ui';
import {
  systemGet,
  systemSave,
  systemDelete,
  triggerJob,
  dateTime,
  type Page,
  type Job,
  type JobRun,
} from '@/api/system';
import { useAuthStore } from '@/stores/auth';
const auth = useAuthStore(),
  message = useMessage(),
  dialog = useDialog();
const rows = ref<Job[]>([]),
  total = ref(0),
  page = ref(1),
  keyword = ref(''),
  busy = ref(false),
  saving = ref(false),
  error = ref(''),
  show = ref(false),
  editing = ref(''),
  runsShow = ref(false),
  runs = ref<JobRun[]>([]),
  runTotal = ref(0),
  runPage = ref(1),
  runJob = ref(''),
  runLoading = ref(false),
  params = ref('{}');
const blank = () => ({
  name: '',
  handler: 'system.heartbeat',
  cron: '0 */5 * * * *',
  enabled: false,
});
const form = ref(blank()),
  handlers = ref<{ label: string; value: string }[]>([]);
async function load() {
  busy.value = true;
  error.value = '';
  try {
    const p = await systemGet<Page<Job>>('/jobs', { page: page.value, keyword: keyword.value });
    rows.value = p.items;
    total.value = p.total;
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
function edit(r?: Job) {
  editing.value = r?.id || '';
  form.value = r ? { ...r } : blank();
  params.value = JSON.stringify(r?.params || {}, null, 2);
  show.value = true;
}
async function save() {
  saving.value = true;
  try {
    const body = { ...form.value, params: JSON.parse(params.value) };
    await systemSave('/jobs', body, editing.value);
    show.value = false;
    message.success('任务已保存');
    await load();
  } catch (e) {
    message.error(String(e));
  } finally {
    saving.value = false;
  }
}
async function execute(r: Job) {
  try {
    await triggerJob(r.id);
    message.success('任务已加入执行队列');
    await load();
  } catch (e) {
    message.error(String(e));
  }
}
async function history(id?: string) {
  if (id) {
    runJob.value = id;
    runPage.value = 1;
  }
  runLoading.value = true;
  runsShow.value = true;
  try {
    const p = await systemGet<Page<JobRun>>('/jobs/' + runJob.value + '/runs', {
      page: runPage.value,
    });
    runs.value = p.items;
    runTotal.value = p.total;
  } catch (e) {
    message.error(String(e));
  } finally {
    runLoading.value = false;
  }
}
function remove(r: Job) {
  dialog.warning({
    title: '删除任务',
    content: '删除“' + r.name + '”？历史执行记录仍会保留。',
    positiveText: '删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await systemDelete('/jobs', r.id);
        await load();
      } catch (e) {
        message.error(String(e));
        return false;
      }
    },
  });
}
const cols: DataTableColumns<Job> = [
  { title: '任务名称', key: 'name', minWidth: 150 },
  {
    title: '执行计划 · UTC',
    key: 'cron',
    minWidth: 160,
    render: (r) => h('span', { class: 'mono' }, r.cron),
  },
  {
    title: '状态',
    key: 'enabled',
    width: 100,
    render: (r) =>
      h(NTag, { bordered: false, type: r.enabled ? 'success' : 'default', size: 'small' }, () =>
        r.run_requested
          ? '待执行'
          : r.lease_until > Date.now()
            ? '运行中'
            : r.enabled
              ? '已启用'
              : '已暂停',
      ),
  },
  {
    title: '下次计划',
    key: 'next_run_at',
    minWidth: 180,
    render: (r) => (r.enabled ? dateTime(r.next_run_at) : '—'),
  },
  {
    title: '操作',
    key: 'actions',
    width: 250,
    render: (r) =>
      h(NSpace, {}, () => [
        auth.hasButton('admin:jobs:update')
          ? h(NButton, { text: true, onClick: () => edit(r) }, () => '编辑')
          : null,
        auth.hasButton('admin:jobs:run')
          ? h(NButton, { text: true, type: 'primary', onClick: () => execute(r) }, () => '执行一次')
          : null,
        h(NButton, { text: true, onClick: () => history(r.id) }, () => '记录'),
        auth.hasButton('admin:jobs:delete')
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () => '删除')
          : null,
      ]),
  },
];
let timer: ReturnType<typeof setInterval>;
onMounted(async () => {
  await load();
  try {
    handlers.value = await systemGet('/job-handlers');
  } catch (e) {
    message.error(String(e));
  }
  timer = setInterval(() => {
    if (runsShow.value) void history();
  }, 4000);
});
onUnmounted(() => clearInterval(timer));
const runCols: DataTableColumns<JobRun> = [
  { title: '开始时间', key: 'started_at', width: 185, render: (r) => dateTime(r.started_at) },
  { title: '状态', key: 'status', width: 100 },
  { title: '来源', key: 'trigger_source', width: 90 },
  {
    title: '执行结果',
    key: 'output',
    render: (r) =>
      h('pre', { style: 'white-space:pre-wrap;font-size:12px' }, JSON.stringify(r.output, null, 2)),
  },
];
</script>
<template>
  <section class="page">
    <header class="page-heading">
      <div>
        <h1>定时任务</h1>
        <p>按计划执行工作，保留每一次运行结果。</p>
      </div>
      <n-button v-if="auth.hasButton('admin:jobs:create')" type="primary" @click="edit()"
        >＋ 新建任务</n-button
      >
    </header>
    <div class="section-note">
      执行计划统一使用 UTC 时区。任务可暂停，也可随时执行一次。中国标准时间为 UTC + 8。
    </div>
    <n-alert v-if="error" type="error">{{ error }}</n-alert>
    <div class="panel">
      <div class="toolbar">
        <n-input
          v-model:value="keyword"
          placeholder="搜索任务名称"
          style="max-width: 320px"
          @keyup.enter="
            page = 1;
            load();
          "
        /><n-space
          ><n-button
            @click="
              page = 1;
              load();
            "
            >查询</n-button
          ><n-button @click="load">刷新</n-button></n-space
        >
      </div>
      <div class="table-pad">
        <n-data-table
          :columns="cols"
          :data="rows"
          :loading="busy"
          :bordered="false"
          :scroll-x="900"
        />
      </div>
      <div class="pagination">
        <n-pagination v-model:page="page" :item-count="total" :page-size="20" @update:page="load" />
      </div>
    </div>
  </section>
  <n-drawer v-model:show="show" width="min(540px, 100vw)"
    ><n-drawer-content :title="editing ? '编辑任务' : '新建任务'" closable
      ><n-form
        ><n-form-item label="任务名称"><n-input v-model:value="form.name" /></n-form-item
        ><n-form-item label="任务处理器"
          ><n-select v-model:value="form.handler" :options="handlers" /></n-form-item
        ><n-form-item label="Cron 表达式（UTC）"
          ><n-input v-model:value="form.cron" placeholder="0 */5 * * * *"
        /></n-form-item>
        <p style="color: #85918c">
          格式：秒 分 时 日 月 星期 [年]。例：0 */5 * * * * 表示每 5 分钟执行。
        </p>
        <n-form-item label="启用计划"><n-switch v-model:value="form.enabled" /></n-form-item
        ><n-form-item label="处理器参数（JSON 对象）"
          ><n-input v-model:value="params" type="textarea" :rows="6" /></n-form-item></n-form
      ><template #footer
        ><n-space
          ><n-button @click="show = false">取消</n-button
          ><n-button type="primary" :loading="saving" @click="save">保存任务</n-button></n-space
        ></template
      ></n-drawer-content
    ></n-drawer
  >
  <n-drawer v-model:show="runsShow" width="min(860px, 100vw)"
    ><n-drawer-content title="运行记录" closable
      ><n-data-table :columns="runCols" :data="runs" :loading="runLoading" /><n-pagination
        v-model:page="runPage"
        :item-count="runTotal"
        :page-size="20"
        style="margin-top: 16px"
        @update:page="history()" /></n-drawer-content
  ></n-drawer>
</template>
