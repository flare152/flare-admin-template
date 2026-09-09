<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { computed } from 'vue';

import { t, translateKey } from '@/i18n';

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
    error.value = errorMessage(e);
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
    message.success(t('job.saved'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
async function execute(r: Job) {
  try {
    await triggerJob(r.id);
    message.success(t('job.queued'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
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
    notifyError(e, message.error);
  } finally {
    runLoading.value = false;
  }
}
function remove(r: Job) {
  dialog.warning({
    title: t('job.deleteTitle'),
    content: t('job.deleteConfirmation', { name: r.name }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await systemDelete('/jobs', r.id);
        await load();
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
const cols = computed<DataTableColumns<Job>>(() => [
  { title: t('job.name'), key: 'name', minWidth: 150 },
  {
    title: () =>
      h(
        NTooltip,
        { trigger: 'click' },
        {
          trigger: () =>
            h(
              'button',
              { type: 'button', class: 'schedule-label', 'aria-label': t('job.timezoneLabel') },
              t('job.schedule'),
            ),
          default: () => t('job.timezoneHelp'),
        },
      ),
    key: 'cron',
    minWidth: 160,
    render: (r) => h('span', { class: 'mono' }, r.cron),
  },
  {
    title: t('common.status'),
    key: 'enabled',
    width: 100,
    render: (r) =>
      h(NTag, { bordered: false, type: r.enabled ? 'success' : 'default', size: 'small' }, () =>
        r.run_requested
          ? t('job.queuedStatus')
          : r.lease_until > Date.now()
            ? t('job.running')
            : r.enabled
              ? t('job.enabled')
              : t('job.paused'),
      ),
  },
  {
    title: t('job.nextRun'),
    key: 'next_run_at',
    minWidth: 180,
    render: (r) => (r.enabled ? dateTime(r.next_run_at) : '—'),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 250,
    render: (r) =>
      h(NSpace, {}, () => [
        auth.hasButton('admin:jobs:update')
          ? h(NButton, { text: true, onClick: () => edit(r) }, () => t('common.edit'))
          : null,
        auth.hasButton('admin:jobs:run')
          ? h(NButton, { text: true, type: 'primary', onClick: () => execute(r) }, () =>
              t('job.runNow'),
            )
          : null,
        h(NButton, { text: true, onClick: () => history(r.id) }, () => t('job.history')),
        auth.hasButton('admin:jobs:delete')
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () =>
              t('common.delete'),
            )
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
    notifyError(e, message.error);
  }
  timer = setInterval(() => {
    if (runsShow.value) void history();
  }, 4000);
});
onUnmounted(() => clearInterval(timer));
const runCols = computed<DataTableColumns<JobRun>>(() => [
  {
    title: t('job.startedAt'),
    key: 'started_at',
    width: 185,
    render: (r) => dateTime(r.started_at),
  },
  {
    title: t('common.status'),
    key: 'status',
    width: 120,
    render: (r) => translateKey('job.status.' + r.status),
  },
  {
    title: t('job.source'),
    key: 'trigger_source',
    width: 110,
    render: (r) => translateKey('job.trigger.' + r.trigger_source),
  },
  {
    title: t('job.result'),
    key: 'output',
    render: (r) =>
      h(
        'pre',
        { style: 'white-space:pre-wrap;font-size:12px' },
        JSON.stringify(
          r.output && typeof r.output === 'object' && 'message_key' in r.output
            ? { ...r.output, message: translateKey(String(r.output.message_key)) }
            : r.output,
          null,
          2,
        ),
      ),
  },
]);
</script>
<template>
  <section class="page table-page" :aria-label="t('job.title')">
    <n-alert v-if="error" type="error" style="margin-bottom: 16px"
      >{{ error }} <n-button text @click="load">{{ t('common.reload') }}</n-button></n-alert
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
          :placeholder="t('job.searchPlaceholder')"
          :aria-label="t('job.searchPlaceholder')"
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
          >{{ t('common.search') }}</n-button
        ><n-button
          @click="
            keyword = '';
            page = 1;
            load();
          "
          >{{ t('common.reset') }}</n-button
        ><n-button quaternary :disabled="busy" @click="load">{{
          t('common.refresh')
        }}</n-button></template
      >
      <template #actions
        ><n-button v-if="auth.hasButton('admin:jobs:create')" type="primary" @click="edit()">{{
          t('job.createWithIcon')
        }}</n-button></template
      >
      <template #table
        ><n-data-table flex-height :columns="cols" :data="rows" :bordered="false" :scroll-x="900"
          ><template #empty><n-empty :description="t('job.empty')" /></template></n-data-table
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
    ><n-drawer-content :title="editing ? t('job.edit') : t('job.create')" closable
      ><n-form
        ><n-form-item :label="t('job.name')"><n-input v-model:value="form.name" /></n-form-item
        ><n-form-item :label="t('job.handler')"
          ><n-select
            v-model:value="form.handler"
            :options="
              handlers.map((handler) => ({
                ...handler,
                label: translateKey('job.handler.' + handler.value, handler.label),
              }))
            " /></n-form-item
        ><n-form-item :label="t('job.cron')"
          ><n-input v-model:value="form.cron" placeholder="0 */5 * * * *"
        /></n-form-item>
        <p style="color: #85918c">
          {{ t('job.cronHelp') }}
        </p>
        <n-form-item :label="t('job.enable')"><n-switch v-model:value="form.enabled" /></n-form-item
        ><n-form-item :label="t('job.params')"
          ><n-input v-model:value="params" type="textarea" :rows="6" /></n-form-item></n-form
      ><template #footer
        ><n-space
          ><n-button @click="show = false">{{ t('common.cancel') }}</n-button
          ><n-button type="primary" :loading="saving" @click="save">{{
            t('job.save')
          }}</n-button></n-space
        ></template
      ></n-drawer-content
    ></n-drawer
  >
  <n-drawer v-model:show="runsShow" width="min(860px, 100vw)"
    ><n-drawer-content :title="t('job.runs')" closable
      ><n-data-table :columns="runCols" :data="runs" :loading="runLoading" /><n-pagination
        v-model:page="runPage"
        :item-count="runTotal"
        :page-size="20"
        style="margin-top: 16px"
        @update:page="history()" /></n-drawer-content
  ></n-drawer>
</template>
