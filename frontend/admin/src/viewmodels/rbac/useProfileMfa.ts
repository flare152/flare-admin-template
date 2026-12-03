import { ref } from 'vue';
import { useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { notifyError } from '@/api/errors';
import {
  confirmMfa,
  disableMfa,
  fetchMfaStatus,
  startMfaEnrollment,
  verifyMfa,
  type MfaStatus,
} from '@/api/admin';

/** The signed-in staff member's second factor: enrol, confirm, verify, disable. */
export function useProfileMfa() {
  const message = useMessage();
  const status = ref<MfaStatus>(),
    busy = ref(false),
    currentPassword = ref(''),
    code = ref(''),
    /** Shown once after enrollment; cleared when dismissed. */
    provisioningUri = ref(''),
    recoveryCodes = ref<string[]>([]);
  async function load() {
    try {
      status.value = await fetchMfaStatus();
    } catch (e) {
      notifyError(e, message.error);
    }
  }
  async function run(action: () => Promise<unknown>) {
    busy.value = true;
    try {
      await action();
      code.value = '';
      currentPassword.value = '';
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      busy.value = false;
    }
  }
  const enroll = () =>
    run(async () => {
      provisioningUri.value = (await startMfaEnrollment(currentPassword.value)).provisioning_uri;
    });
  const confirm = () =>
    run(async () => {
      recoveryCodes.value = (await confirmMfa(code.value.trim())).recovery_codes;
      provisioningUri.value = '';
      message.success(t('mfa.enabled'));
    });
  const verify = () =>
    run(async () => {
      await verifyMfa(code.value.trim());
      message.success(t('mfa.verified'));
    });
  const disable = () =>
    run(async () => {
      await disableMfa(currentPassword.value, code.value.trim());
      message.success(t('mfa.disabled'));
    });
  return {
    status,
    busy,
    currentPassword,
    code,
    provisioningUri,
    recoveryCodes,
    load,
    enroll,
    confirm,
    verify,
    disable,
  };
}
