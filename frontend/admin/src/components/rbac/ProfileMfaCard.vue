<script setup lang="ts">
import { onMounted } from 'vue';
import { t } from '@/i18n';
import { dateTime } from '@/utils/format';
import { useProfileMfa } from '@/viewmodels/rbac/useProfileMfa';
const {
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
} = useProfileMfa();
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
