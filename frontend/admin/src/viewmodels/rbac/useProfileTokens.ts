import { ref } from 'vue';
import { useDialog, useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { notifyError } from '@/api/errors';
import { createMyToken, listMyTokens, revokeMyToken, type PersonalToken } from '@/api/admin';

export type { PersonalToken };

/** The signed-in staff member's personal access tokens. */
export function useProfileTokens() {
  const message = useMessage(),
    dialog = useDialog();
  const rows = ref<PersonalToken[]>([]),
    loading = ref(false),
    name = ref(''),
    days = ref<number | null>(90),
    creating = ref(false),
    /** The secret is returned once; it is only kept until the user dismisses it. */
    issued = ref('');
  async function load() {
    loading.value = true;
    try {
      rows.value = await listMyTokens();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      loading.value = false;
    }
  }
  async function create() {
    if (!name.value.trim()) return message.warning(t('token.nameRequired'));
    creating.value = true;
    try {
      issued.value = (await createMyToken(name.value.trim(), days.value)).token;
      name.value = '';
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      creating.value = false;
    }
  }
  function revoke(row: PersonalToken) {
    dialog.warning({
      title: t('token.revoke'),
      content: t('token.revokeConfirmation', { name: row.name }),
      positiveText: t('token.revoke'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await revokeMyToken(row.id);
          await load();
        } catch (e) {
          notifyError(e, message.error);
          return false;
        }
      },
    });
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(issued.value);
      message.success(t('user.copied'));
    } catch {
      message.error(t('user.copyFailed'));
    }
  }
  return { rows, loading, name, days, creating, issued, load, create, revoke, copy };
}
