<script setup lang="ts">
import { notifyError } from '@/api/errors';
import { onMounted, ref } from 'vue';
import { t } from '@/i18n';
import { useMessage } from 'naive-ui';
import {
  confirmMfa,
  disableMfa,
  fetchMfaStatus,
  startMfaEnrollment,
  verifyMfa,
  type MfaStatus,
} from '@/api/admin';
import { dateTime } from '@/api/system';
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
onMounted(load);
</script>
<template>
  <n-card :title="t('mfa.title')" size="small" class="panel-card">
    <n-space v-if="status" vertical :size="12" style="max-width: 560px">
      <n-descriptions label-placement="left" :column="1" bordered size="small">
        <n-descriptions-item :label="t('common.status')">{{
          status.enabled ? t('common.enabled') : t('common.disabled')
        }}</n-descriptions-item>
        <n-descriptions-item v-if="status.enabled" :label="t('mfa.recoveryRemaining')">{{
          status.recovery_codes_remaining
        }}</n-descriptions-item>
        <n-descriptions-item v-if="status.verified_until" :label="t('mfa.verifiedUntil')">{{
          dateTime(status.verified_until)
        }}</n-descriptions-item>
      </n-descriptions>
      <n-alert
        v-if="recoveryCodes.length"
        type="warning"
        :title="t('mfa.recoveryCodes')"
        closable
        @close="recoveryCodes = []"
        ><code>{{ recoveryCodes.join('  ') }}</code></n-alert
      >
      <n-alert v-if="provisioningUri" type="info" :title="t('mfa.scan')"
        ><n-input readonly :value="provisioningUri"
      /></n-alert>
      <n-input
        v-if="!status.enabled && !provisioningUri"
        v-model:value="currentPassword"
        type="password"
        show-password-on="click"
        :placeholder="t('profile.currentPassword')"
      />
      <n-button
        v-if="!status.enabled && !provisioningUri"
        type="primary"
        :loading="busy"
        :disabled="!currentPassword"
        @click="enroll"
        >{{ t('mfa.enroll') }}</n-button
      >
      <template v-if="provisioningUri || status.enabled">
        <n-input
          v-if="status.enabled"
          v-model:value="currentPassword"
          type="password"
          show-password-on="click"
          :placeholder="t('mfa.passwordToDisable')"
        />
        <n-input
          v-model:value="code"
          :maxlength="128"
          autocomplete="one-time-code"
          :placeholder="t('mfa.codePlaceholder')"
        />
        <n-space>
          <n-button
            v-if="provisioningUri"
            type="primary"
            :loading="busy"
            :disabled="!code"
            @click="confirm"
            >{{ t('mfa.confirm') }}</n-button
          >
          <template v-else>
            <n-button :loading="busy" :disabled="!code" @click="verify">{{
              t('mfa.verify')
            }}</n-button>
            <n-button
              type="error"
              secondary
              :loading="busy"
              :disabled="!code || !currentPassword"
              @click="disable"
              >{{ t('mfa.disable') }}</n-button
            >
          </template>
        </n-space>
      </template>
    </n-space>
  </n-card>
</template>
