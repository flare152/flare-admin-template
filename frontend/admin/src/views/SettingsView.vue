<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { localizedText, t, type Translations } from '@/i18n';

import TranslationFields from '@/components/TranslationFields.vue';
import { ref, computed, onMounted } from 'vue';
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
  useMessage,
} from 'naive-ui';
import { http, unwrap, type ApiResponse } from '@/api/http';
import { listTenants } from '@/modules/iam/api/tenants';
import { useAuthStore } from '@/stores/auth';
type Values = {
  site_name_i18n?: Translations | null;
  login_title_i18n?: Translations | null;
  login_description_i18n?: Translations | null;
  site_name: string | null;
  login_title: string | null;
  login_description: string | null;
  captcha_enabled: boolean | null;
};
type Settings = {
  mode: 'single' | 'multi';
  scope: string | null;
  snapshot: { overrides: Values; inherited: Values; effective: Values; revision: number };
};
type Binding = { hostname: string; tenant_id: string };
const auth = useAuthStore(),
  message = useMessage(),
  loading = ref(false),
  saving = ref(false),
  error = ref(''),
  selected = ref(''),
  data = ref<Settings>(),
  values = ref<Values>({
    site_name: null,
    login_title: null,
    login_description: null,
    captcha_enabled: null,
  });
const tenants = ref<{ label: string; value: string }[]>([]),
  bindings = ref<Binding[]>([]),
  domainSaving = ref(false),
  domainsReady = ref(false);
const isPlatform = computed(() => !auth.tenantId && auth.appMode === 'multi');
/** Login domains are a platform capability with their own code. */
const canDomains = computed(() => isPlatform.value && auth.hasButton('admin:rbac:tenants:domains'));
const scopes = computed(() => [{ label: t('settings.defaults'), value: '' }, ...tenants.value]);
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
const params = () => (selected.value ? { tenant_id: selected.value } : {});
async function load() {
  loading.value = true;
  error.value = '';
  data.value = undefined;
  try {
    data.value = await unwrap(
      http.get<ApiResponse<Settings>>('/api/v1/admin/system/settings', { params: params() }),
    );
    values.value = { ...data.value.snapshot.overrides };
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
async function save() {
  if (!data.value) return;
  saving.value = true;
  try {
    data.value = await unwrap(
      http.put<ApiResponse<Settings>>(
        '/api/v1/admin/system/settings',
        { overrides: values.value, revision: data.value.snapshot.revision },
        { params: params() },
      ),
    );
    values.value = { ...data.value.snapshot.overrides };
    await auth.ensureMe(true);
    message.success(t('settings.saved'));
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
async function saveDomains() {
  domainSaving.value = true;
  try {
    bindings.value = await unwrap(
      http.put<ApiResponse<Binding[]>>('/api/v1/admin/system/domains', bindings.value),
    );
    message.success(t('settings.domainsSaved'));
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    domainSaving.value = false;
  }
}
async function loadPlatform() {
  if (!isPlatform.value) return;
  domainsReady.value = false;
  try {
    const [rows, domains] = await Promise.all([
      auth.hasButton('catalog:tenants:read') ? listTenants({ limit: 100 }) : [],
      canDomains.value
        ? unwrap(http.get<ApiResponse<Binding[]>>('/api/v1/admin/system/domains'))
        : [],
    ]);
    tenants.value = rows.map((t) => ({ label: t.name + ' (' + t.code + ')', value: t.tenant_id }));
    bindings.value = domains;
    domainsReady.value = true;
  } catch (e) {
    message.error(t('settings.domainsLoadFailed', { reason: errorMessage(e) }));
  }
}
onMounted(async () => {
  await load();
  await loadPlatform();
});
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
      ><n-form
        @submit.prevent="save"
        :disabled="loading || saving || !auth.hasButton('admin:settings:update')"
      >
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
                :disabled="saving || !auth.hasButton('admin:settings:update')"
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
            ><n-button
              v-if="auth.hasButton('admin:settings:update')"
              type="primary"
              attr-type="submit"
              :loading="saving"
              >{{ t('settings.save') }}</n-button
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
