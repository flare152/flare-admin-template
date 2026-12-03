import { computed, ref } from 'vue';
import { useDialog, useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import {
  systemDelete,
  systemGet,
  systemSave,
  triggerJob,
  type Job,
  type JobRun,
  type Page,
} from '@/api/system';
import { useAuthStore } from '@/stores/auth';

export type { Job, JobRun };

const blank = () => ({
  name: '',
  handler: 'system.heartbeat',
  cron: '0 */5 * * * *',
  enabled: false,
});

/** Run history refreshes while its drawer is open. */
const HISTORY_POLL_MS = 4000;

export function useJobs() {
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
    params = ref('{}'),
    form = ref(blank()),
    handlers = ref<{ label: string; value: string }[]>([]);
  const canCreate = computed(() => auth.can(PERMISSIONS.ADMIN_JOBS_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_JOBS_UPDATE)),
    canRun = computed(() => auth.can(PERMISSIONS.ADMIN_JOBS_RUN)),
    canDelete = computed(() => auth.can(PERMISSIONS.ADMIN_JOBS_DELETE));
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
  let timer: ReturnType<typeof setInterval> | undefined;
  /** Loads the page and the handler list, then polls history while its drawer is open. */
  async function start() {
    await load();
    try {
      handlers.value = await systemGet('/job-handlers');
    } catch (e) {
      notifyError(e, message.error);
    }
    timer = setInterval(() => {
      if (runsShow.value) void history();
    }, HISTORY_POLL_MS);
  }
  const stop = () => clearInterval(timer);
  return {
    rows,
    total,
    page,
    keyword,
    busy,
    saving,
    error,
    show,
    editing,
    runsShow,
    runs,
    runTotal,
    runPage,
    runLoading,
    params,
    form,
    handlers,
    canCreate,
    canUpdate,
    canRun,
    canDelete,
    load,
    edit,
    save,
    execute,
    history,
    remove,
    start,
    stop,
  };
}
