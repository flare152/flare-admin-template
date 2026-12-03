import { h, ref } from 'vue';
import { NInput, useDialog, useMessage } from 'naive-ui';
import { notifyError } from '@/api/errors';
import { t } from '@/i18n';

/**
 * Confirms a command whose route requires a stated reason (`x-audit-reason`).
 * `run` receives the trimmed reason; the dialog stays open on failure.
 */
export function useAuditReason() {
  const dialog = useDialog(),
    message = useMessage();
  return (title: string, content: string, run: (reason: string) => Promise<unknown>) => {
    const reason = ref('');
    dialog.warning({
      title,
      content: () =>
        h('div', { style: 'display:grid;gap:12px' }, [
          h('p', { style: 'margin:0' }, content),
          h(NInput, {
            value: reason.value,
            type: 'textarea',
            maxlength: 512,
            placeholder: t('audit.reasonPlaceholder'),
            'onUpdate:value': (v: string) => (reason.value = v),
          }),
        ]),
      positiveText: t('common.confirm'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        const text = reason.value.trim();
        if (!text) {
          message.warning(t('audit.reasonRequired'));
          return false;
        }
        try {
          await run(text);
        } catch (e) {
          notifyError(e, message.error);
          return false;
        }
      },
    });
  };
}
