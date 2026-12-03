<script setup lang="ts">
import { localizedText, t } from '@/i18n';
import TranslationFields from '@/components/TranslationFields.vue';
import { computed, onMounted } from 'vue';
import {
  NCard,
  NForm,
  NFormItem,
  NInput,
  NSelect,
  NButton,
  NSpace,
  NAlert,
  NCheckbox,
  NTag,
} from 'naive-ui';
import { useSettings } from '@/viewmodels/system/useSettings';
const {
  auth,
  loading,
  saving,
  error,
  selected,
  data,
  values,
  tenants,
  bindings,
  domainSaving,
  domainsReady,
  isPlatform,
  canUpdate,
  canDomains,
  scopes,
  load,
  save,
  saveDomains,
  loadPlatform,
  start,
} = useSettings();
const fields = computed(
  () =>
    [
      {
        key: 'site_name',
        translation: 'site_name_i18n',
        label: t('settings.applicationName'),
        max: 64,
      },
      {
        key: 'login_title',
        translation: 'login_title_i18n',
        label: t('settings.loginTitle'),
        max: 64,
      },
      {
        key: 'login_description',
        translation: 'login_description_i18n',
        label: t('settings.loginDescription'),
        max: 160,
      },
    ] as const,
);
onMounted(start);
</script>
<template>
  <section class="page settings-page">
    <header class="page-heading">
      <div>
        <h1>{{ t('settings.title') }}</h1>
        <p>
          {{
            auth.appMode === 'single' ? t('settings.description') : t('settings.tenantDescription')
          }}
        </p>
      </div>
      <n-tag>{{
        auth.appMode === 'single' ? t('settings.singleApplication') : t('settings.multiTenant')
      }}</n-tag>
    </header>
    <n-alert v-if="error" type="error"
      >{{ error }}<n-button @click="load">{{ t('common.reload') }}</n-button></n-alert
    >
    <n-card :title="t('settings.applicationAndLogin')" :segmented="{ content: true }"
      ><n-form @submit.prevent="save" :disabled="loading || saving || !canUpdate">
        <n-form-item v-if="isPlatform" :label="t('settings.scope')"
          ><n-select
            v-model:value="selected"
            :options="scopes"
            :disabled="loading || saving"
            @update:value="load"
        /></n-form-item>
        <p class="setting-note">
          {{ t('settings.inheritanceHelp') }}
        </p>
        <template v-if="data"
          ><n-form-item v-for="field in fields" :key="field.key" :label="field.label"
            ><div class="setting-field">
              <n-checkbox
                :checked="values[field.key] === null"
                @update:checked="
                  (v) =>
                    (values[field.key] = v
                      ? null
                      : String(data!.snapshot.inherited[field.key] || ''))
                "
                >{{ t('settings.inherit') }}</n-checkbox
              ><n-input
                v-if="values[field.key] !== null"
                v-model:value="values[field.key]"
                :maxlength="field.max"
                :placeholder="field.label"
              /><span v-else class="inherited">{{
                localizedText(
                  String(data.snapshot.inherited[field.key] ?? ''),
                  data.snapshot.inherited[field.translation],
                )
              }}</span>
              <n-checkbox
                :checked="values[field.translation] == null"
                @update:checked="values[field.translation] = $event ? null : {}"
                >{{ t('i18n.inheritTranslations') }}</n-checkbox
              >
              <TranslationFields
                v-if="values[field.translation] != null"
                v-model:value="values[field.translation]"
                :max-length="field.max"
                :disabled="saving || !canUpdate"
              /></div
          ></n-form-item>
          <n-form-item :label="t('settings.captcha')"
            ><n-select
              :options="
                [
                  {
                    label: t('i18n.inheritedValue', {
                      value: data.snapshot.inherited.captcha_enabled
                        ? t('settings.on')
                        : t('settings.off'),
                    }),
                    value: 'inherit',
                  },
                  { label: t('settings.enableCaptcha'), value: 'on' },
                  { label: t('settings.disableCaptcha'), value: 'off' },
                ].map((x) => ({ ...x, value: x.value }))
              "
              :value="
                values.captcha_enabled === null ? 'inherit' : values.captcha_enabled ? 'on' : 'off'
              "
              @update:value="(v) => (values.captcha_enabled = v === 'inherit' ? null : v === 'on')"
          /></n-form-item>
          <p class="setting-note">
            {{ t('settings.captchaHelp') }}
          </p>
          <p v-if="auth.appMode === 'multi'" class="setting-note">
            {{ t('settings.entryHelp') }}
          </p>
          <n-space
            ><n-button v-if="canUpdate" type="primary" attr-type="submit" :loading="saving">{{
              t('settings.save')
            }}</n-button
            ><n-button :disabled="saving" @click="load">{{ t('common.reload') }}</n-button></n-space
          ></template
        >
        <p v-else-if="loading">{{ t('settings.loading') }}</p></n-form
      ></n-card
    >
    <n-card
      v-if="canDomains"
      :title="t('settings.domains')"
      :segmented="{ content: true }"
      style="margin-top: 24px"
      ><p class="setting-note">
        {{ t('settings.domainsHelp') }}
      </p>
      <template v-if="domainsReady"
        ><div v-for="(binding, i) in bindings" :key="i" class="domain-row">
          <n-input
            v-model:value="binding.hostname"
            placeholder="team.example.com"
            :disabled="domainSaving"
            :aria-label="t('settings.domainLabel', { index: i + 1 })"
          /><n-select
            v-model:value="binding.tenant_id"
            :options="tenants"
            :placeholder="t('settings.selectTenant')"
            :disabled="domainSaving"
          /><n-button :disabled="domainSaving" @click="bindings.splice(i, 1)">{{
            t('settings.removeDomain')
          }}</n-button>
        </div>
        <p v-if="!bindings.length" class="setting-note">
          {{ t('settings.noDomains') }}
        </p>
        <n-space
          ><n-button
            :disabled="domainSaving"
            @click="bindings.push({ hostname: '', tenant_id: '' })"
            >{{ t('settings.addDomain') }}</n-button
          ><n-button type="primary" :loading="domainSaving" @click="saveDomains">{{
            t('settings.saveDomains')
          }}</n-button></n-space
        ></template
      ><n-button v-else @click="loadPlatform">{{ t('settings.loadDomains') }}</n-button></n-card
    >
  </section>
</template>
<style scoped>
.settings-page {
  max-width: 1000px;
}
.setting-note,
.inherited {
  color: var(--n-text-color-3);
  line-height: 1.8;
}
.setting-field {
  display: grid;
  gap: 12px;
  width: 100%;
}
.domain-row {
  display: grid;
  grid-template-columns: 1fr 1fr auto;
  gap: 12px;
  margin-bottom: 16px;
}
@media (max-width: 600px) {
  .domain-row {
    grid-template-columns: 1fr;
  }
  .page-heading {
    align-items: flex-start;
  }
}
</style>
