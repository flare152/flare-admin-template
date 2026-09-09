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
const scopes = computed(() => [{ label: t('系统默认配置'), value: '' }, ...tenants.value]);
const fields = computed(
  () =>
    [
      { key: 'site_name', translation: 'site_name_i18n', label: t('应用名称'), max: 64 },
      { key: 'login_title', translation: 'login_title_i18n', label: t('登录标题'), max: 64 },
      {
        key: 'login_description',
        translation: 'login_description_i18n',
        label: t('登录说明'),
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
    message.success(t('配置已保存，下次登录立即生效'));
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
    message.success(t('域名绑定已保存'));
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
      listTenants(),
      unwrap(http.get<ApiResponse<Binding[]>>('/api/v1/admin/system/domains')),
    ]);
    tenants.value = rows.map((t) => ({ label: t.name + ' (' + t.code + ')', value: t.id }));
    bindings.value = domains;
    domainsReady.value = true;
  } catch (e) {
    message.error(t('租户域名加载失败：') + errorMessage(e));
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
        <h1>{{ t('系统配置') }}</h1>
        <p>
          {{
            auth.appMode === 'single'
              ? t('管理应用品牌与登录验证。')
              : t('统一默认配置，为每个租户保留独立设置。')
          }}
        </p>
      </div>
      <n-tag>{{ auth.appMode === 'single' ? t('单应用模式') : t('多租户模式') }}</n-tag>
    </header>
    <n-alert v-if="error" type="error"
      >{{ error }}<n-button @click="load">{{ t('重新加载') }}</n-button></n-alert
    >
    <n-card :title="t('应用与登录')" :segmented="{ content: true }"
      ><n-form
        @submit.prevent="save"
        :disabled="loading || saving || !auth.hasButton('admin:settings:update')"
      >
        <n-form-item v-if="isPlatform" :label="t('配置范围')"
          ><n-select
            v-model:value="selected"
            :options="scopes"
            :disabled="loading || saving"
            @update:value="load"
        /></n-form-item>
        <p class="setting-note">
          {{ t('勾选“继承默认值”后，该项会跟随系统默认配置；取消勾选可单独设置。') }}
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
                >{{ t('继承默认值') }}</n-checkbox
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
          <n-form-item :label="t('登录验证码')"
            ><n-select
              :options="
                [
                  {
                    label: t('i18n.inheritedValue', {
                      value: data.snapshot.inherited.captcha_enabled ? t('开启') : t('关闭'),
                    }),
                    value: 'inherit',
                  },
                  { label: t('开启图形验证码'), value: 'on' },
                  { label: t('关闭图形验证码'), value: 'off' },
                ].map((x) => ({ ...x, value: x.value }))
              "
              :value="
                values.captcha_enabled === null ? 'inherit' : values.captcha_enabled ? 'on' : 'off'
              "
              @update:value="(v) => (values.captcha_enabled = v === 'inherit' ? null : v === 'on')"
          /></n-form-item>
          <p class="setting-note">
            {{
              t('开启后，账号密码登录必须通过图形验证码验证。验证码有效期 2 分钟，仅可使用一次。')
            }}
          </p>
          <p v-if="auth.appMode === 'multi'" class="setting-note">
            {{
              t(
                '平台与默认应用共用主入口，任一开启验证码则主入口统一验证；独立租户域名使用各自配置。',
              )
            }}
          </p>
          <n-space
            ><n-button
              v-if="auth.hasButton('admin:settings:update')"
              type="primary"
              attr-type="submit"
              :loading="saving"
              >{{ t('保存配置') }}</n-button
            ><n-button :disabled="saving" @click="load">{{ t('重新加载') }}</n-button></n-space
          ></template
        >
        <p v-else-if="loading">{{ t('正在加载配置…') }}</p></n-form
      ></n-card
    >
    <n-card
      v-if="isPlatform"
      :title="t('租户登录域名')"
      :segmented="{ content: true }"
      style="margin-top: 24px"
      ><p class="setting-note">
        {{
          t(
            '每个域名对应一个租户，访问该域名即可登录，无需输入租户编码。请先完成 DNS 与反向代理配置。填写小写域名，不含协议或端口。',
          )
        }}
      </p>
      <template v-if="domainsReady"
        ><div v-for="(binding, i) in bindings" :key="i" class="domain-row">
          <n-input
            v-model:value="binding.hostname"
            placeholder="team.example.com"
            :disabled="domainSaving"
            :aria-label="t('域名 ') + (i + 1)"
          /><n-select
            v-model:value="binding.tenant_id"
            :options="tenants"
            :placeholder="t('选择租户')"
            :disabled="domainSaving"
          /><n-button :disabled="domainSaving" @click="bindings.splice(i, 1)">{{
            t('移除')
          }}</n-button>
        </div>
        <p v-if="!bindings.length" class="setting-note">
          {{ t('暂无独立域名。主入口仍使用默认工作空间。') }}
        </p>
        <n-space
          ><n-button
            :disabled="domainSaving"
            @click="bindings.push({ hostname: '', tenant_id: '' })"
            >{{ t('添加域名') }}</n-button
          ><n-button type="primary" :loading="domainSaving" @click="saveDomains">{{
            t('保存域名绑定')
          }}</n-button></n-space
        ></template
      ><n-button v-else @click="loadPlatform">{{ t('加载租户域名') }}</n-button></n-card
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
