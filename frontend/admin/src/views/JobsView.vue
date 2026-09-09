<script setup lang="ts">
import { computed } from 'vue';

import { t, systemText } from '@/i18n';

import { ref, h, onMounted, onUnmounted } from 'vue';
import {
  NButton,
  NTag,
  NSpace,
  NTooltip,
  useMessage,
  useDialog,
  type DataTableColumns,
} from 'naive-ui';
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
import ListPage from '@/components/ListPage/ListPage.vue';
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
    error.value = e instanceof Error ? e.message : t('请求失败，请重试');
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
    message.success(t('任务已保存'));
    await load();
  } catch (e) {
    message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
  } finally {
    saving.value = false;
  }
}
async function execute(r: Job) {
  try {
    await triggerJob(r.id);
    message.success(t('任务已加入执行队列'));
    await load();
  } catch (e) {
    message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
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
    message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
  } finally {
    runLoading.value = false;
  }
}
function remove(r: Job) {
  dialog.warning({
    title: t('删除任务'),
    content: t('删除“') + r.name + t('”？历史执行记录仍会保留。'),
    positiveText: t('删除'),
    negativeText: t('取消'),
    onPositiveClick: async () => {
      try {
        await systemDelete('/jobs', r.id);
        await load();
      } catch (e) {
        message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
        return false;
      }
    },
  });
}
const cols = computed<DataTableColumns<Job>>(() => [
  { title: t('任务名称'), key: 'name', minWidth: 150 },
  {
    title: () =>
      h(
        NTooltip,
        { trigger: 'click' },
        {
          trigger: () =>
            h(
              'button',
              { type: 'button', class: 'schedule-label', 'aria-label': t('执行计划时区说明') },
              t('执行计划 · UTC ⓘ'),
            ),
          default: () =>
            t('计划按 UTC 时区执行。北京时间为 UTC + 8；下次计划按浏览器本地时间显示。'),
        },
      ),
    key: 'cron',
    minWidth: 160,
    render: (r) => h('span', { class: 'mono' }, r.cron),
  },
  {
    title: t('状态'),
    key: 'enabled',
    width: 100,
    render: (r) =>
      h(NTag, { bordered: false, type: r.enabled ? 'success' : 'default', size: 'small' }, () =>
        r.run_requested
          ? t('待执行')
          : r.lease_until > Date.now()
            ? t('运行中')
            : r.enabled
              ? t('已启用')
              : t('已暂停'),
      ),
  },
  {
    title: t('下次计划'),
    key: 'next_run_at',
    minWidth: 180,
    render: (r) => (r.enabled ? dateTime(r.next_run_at) : '—'),
  },
  {
    title: t('操作'),
    key: 'actions',
    width: 250,
    render: (r) =>
      h(NSpace, {}, () => [
        auth.hasButton('admin:jobs:update')
          ? h(NButton, { text: true, onClick: () => edit(r) }, () => t('编辑'))
          : null,
        auth.hasButton('admin:jobs:run')
          ? h(NButton, { text: true, type: 'primary', onClick: () => execute(r) }, () =>
              t('执行一次'),
            )
          : null,
        h(NButton, { text: true, onClick: () => history(r.id) }, () => t('记录')),
        auth.hasButton('admin:jobs:delete')
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () => t('删除'))
          : null,
      ]),
  },
]);
let timer: ReturnType<typeof setInterval>;
onMounted(async () => {
  await load();
  try {
    handlers.value = await systemGet('/job-handlers');
  } catch (e) {
    message.error(e instanceof Error ? e.message : t('请求失败，请重试'));
  }
  timer = setInterval(() => {
    if (runsShow.value) void history();
  }, 4000);
});
onUnmounted(() => clearInterval(timer));
const runCols = computed<DataTableColumns<JobRun>>(() => [
  { title: t('开始时间'), key: 'started_at', width: 185, render: (r) => dateTime(r.started_at) },
  {
    title: t('状态'),
    key: 'status',
    width: 120,
    render: (r) => systemText('job.status.' + r.status),
  },
  {
    title: t('来源'),
    key: 'trigger_source',
    width: 110,
    render: (r) => systemText('job.trigger.' + r.trigger_source),
  },
  {
    title: t('执行结果'),
    key: 'output',
    render: (r) =>
      h(
        'pre',
        { style: 'white-space:pre-wrap;font-size:12px' },
        JSON.stringify(
          r.output && typeof r.output === 'object' && 'message_key' in r.output
            ? { ...r.output, message: systemText(String(r.output.message_key)) }
            : r.output,
          null,
          2,
        ),
      ),
  },
]);
</script>
<template>
  <section class="page table-page" :aria-label="t('定时任务')">
    <n-alert v-if="error" type="error" style="margin-bottom: 16px"
      >{{ error }} <n-button text @click="load">{{ t('重新加载') }}</n-button></n-alert
    >
    <ListPage
      :loading="busy"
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
          :placeholder="t('搜索任务名称')"
          :aria-label="t('搜索任务名称')"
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
        ><n-button quaternary :disabled="busy" @click="load">{{ t('刷新') }}</n-button></template
      >
      <template #actions
        ><n-button v-if="auth.hasButton('admin:jobs:create')" type="primary" @click="edit()">{{
          t('＋ 新建任务')
        }}</n-button></template
      >
      <template #table
        ><n-data-table flex-height :columns="cols" :data="rows" :bordered="false" :scroll-x="900"
          ><template #empty><n-empty :description="t('暂无匹配任务')" /></template></n-data-table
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
  <n-drawer v-model:show="show" width="min(540px, 100vw)"
    ><n-drawer-content :title="editing ? t('编辑任务') : t('新建任务')" closable
      ><n-form
        ><n-form-item :label="t('任务名称')"><n-input v-model:value="form.name" /></n-form-item
        ><n-form-item :label="t('任务处理器')"
          ><n-select
            v-model:value="form.handler"
            :options="
              handlers.map((handler) => ({ ...handler, label: systemText(handler.label) }))
            " /></n-form-item
        ><n-form-item :label="t('Cron 表达式（UTC）')"
          ><n-input v-model:value="form.cron" placeholder="0 */5 * * * *"
        /></n-form-item>
        <p style="color: #85918c">
          {{
            t(
              '使用 UTC 时区（北京时间减 8 小时）。格式：秒 分 时 日 月 星期 [年]。例：0 */5 * * * * 表示每 5 分钟执行。',
            )
          }}
        </p>
        <n-form-item :label="t('启用计划')"><n-switch v-model:value="form.enabled" /></n-form-item
        ><n-form-item :label="t('处理器参数（JSON 对象）')"
          ><n-input v-model:value="params" type="textarea" :rows="6" /></n-form-item></n-form
      ><template #footer
        ><n-space
          ><n-button @click="show = false">{{ t('取消') }}</n-button
          ><n-button type="primary" :loading="saving" @click="save">{{
            t('保存任务')
          }}</n-button></n-space
        ></template
      ></n-drawer-content
    ></n-drawer
  >
  <n-drawer v-model:show="runsShow" width="min(860px, 100vw)"
    ><n-drawer-content :title="t('运行记录')" closable
      ><n-data-table :columns="runCols" :data="runs" :loading="runLoading" /><n-pagination
        v-model:page="runPage"
        :item-count="runTotal"
        :page-size="20"
        style="margin-top: 16px"
        @update:page="history()" /></n-drawer-content
  ></n-drawer>
</template>
