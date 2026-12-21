<script setup lang="ts">
import { onMounted } from 'vue';
import { NQrCode, NRadio, NRadioGroup } from 'naive-ui';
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
  authenticator,
  authenticators,
  secretKey,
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
        <n-descriptions-item
          v-if="status.enabled && status.authenticator"
          :label="t('mfa.authenticator')"
          >{{ t(`mfa.app.${status.authenticator}`) }}</n-descriptions-item
        >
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
      <n-alert v-if="provisioningUri" type="info" :title="t(`mfa.steps.${authenticator}`)">
        <n-space v-if="authenticator !== 'flare'" vertical :size="8">
          <n-qr-code :value="provisioningUri" :size="168" :aria-label="t('mfa.qrCode')" />
          <n-text depth="3">{{ t('mfa.secretKey') }}</n-text>
          <code>{{ secretKey }}</code>
        </n-space>
        <n-input
          v-else
          readonly
          type="textarea"
          :autosize="{ minRows: 2 }"
          :value="provisioningUri"
        />
      </n-alert>
      <n-radio-group
        v-if="!status.enabled && !provisioningUri"
        v-model:value="authenticator"
        :aria-label="t('mfa.authenticator')"
      >
        <n-space vertical :size="8">
          <n-radio v-for="app in authenticators" :key="app" :value="app">
            {{ t(`mfa.app.${app}`) }}
            <n-text depth="3">· {{ t(`mfa.appHint.${app}`) }}</n-text>
          </n-radio>
        </n-space>
      </n-radio-group>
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
