import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import {
  deleteNotice,
  listNotices,
  saveNotice,
  type Notice,
  type NoticeInput,
  type NoticeLevel,
} from '@/api/notices';
import { useAuthStore } from '@/stores/auth';
import { useAuditReason } from '@/viewmodels/useAuditReason';

export type { Notice, NoticeLevel };
export const NOTICE_PAGE_SIZE = 20;

export const blankNoticeForm = () => ({
  title: '',
  body: '',
  level: 'info' as NoticeLevel,
  /** Comma or space separated employee IDs; empty means everyone. */
  audience: '',
  starts_at: null as number | null,
  ends_at: null as number | null,
  is_active: true,
});
export type NoticeForm = ReturnType<typeof blankNoticeForm>;

/** The request body for a form, or the i18n key of the first validation failure. */
export function noticeInput(f: NoticeForm): { input: NoticeInput } | { invalid: string } {
  const ids = f.audience.split(/[\s,]+/).filter(Boolean);
  if (!f.title.trim()) return { invalid: 'notice.titleRequired' };
  if (ids.some((id) => !/^[0-9]{1,20}$/.test(id))) return { invalid: 'notice.audienceInvalid' };
  return {
    input: {
      title: f.title.trim(),
      body: f.body,
      level: f.level,
      audience: ids.length ? ids : '*',
      starts_at: f.starts_at,
      ends_at: f.ends_at,
      is_active: f.is_active,
    },
  };
}

export const noticeLevelTag = (level: NoticeLevel) =>
  level === 'critical' ? 'error' : level === 'warning' ? 'warning' : 'info';

export function useNotices() {
  const auth = useAuthStore(),
    message = useMessage(),
    confirmWithReason = useAuditReason();
  const rows = ref<Notice[]>([]),
    total = ref(0),
    page = ref(1),
    keyword = ref(''),
    loading = ref(false),
    error = ref(''),
    show = ref(false),
    saving = ref(false),
    editing = ref<Notice>(),
    form = ref(blankNoticeForm());
  const canWrite = computed(() => auth.can(PERMISSIONS.ADMIN_NOTICES_WRITE));
  const levels = computed(() =>
    (['info', 'warning', 'critical'] as const).map((value) => ({
      value,
      label: t(`notice.level.${value}`),
    })),
  );
  async function load() {
    loading.value = true;
    error.value = '';
    try {
      const result = await listNotices(
        page.value,
        NOTICE_PAGE_SIZE,
        keyword.value.trim() || undefined,
      );
      rows.value = result.items;
      total.value = result.total;
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }
  function search() {
    page.value = 1;
    void load();
  }
  function edit(row?: Notice) {
    editing.value = row;
    form.value = row
      ? {
          title: row.title,
          body: row.body,
          level: row.level,
          audience: row.audience === '*' ? '' : row.audience.join(', '),
          starts_at: row.starts_at,
          ends_at: row.ends_at,
          is_active: row.is_active,
        }
      : blankNoticeForm();
    show.value = true;
  }
  async function save() {
    const checked = noticeInput(form.value);
    if ('invalid' in checked) return message.warning(t(checked.invalid));
    saving.value = true;
    try {
      await saveNotice(checked.input, editing.value?.id);
      show.value = false;
      message.success(t('common.saved'));
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  function remove(row: Notice) {
    confirmWithReason(
      t('common.delete'),
      t('notice.deleteConfirmation', { name: row.title }),
      async (reason) => {
        await deleteNotice(row.id, reason);
        message.success(t('common.deleted'));
        await load();
      },
    );
  }
  return {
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
  };
}
