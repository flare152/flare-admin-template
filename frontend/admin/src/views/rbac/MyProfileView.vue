<template>
  <div class="rbac-page">
    <n-card :title="t('个人资料')" size="small" :bordered="true" class="panel-card">
      <n-spin :show="loading">
        <n-space vertical :size="16" style="max-width: 560px">
          <n-alert type="info" :bordered="false">
            {{ t('在此修改登录密码、展示名称与头像等。用户名由系统管理，不可在此更改。') }}
          </n-alert>
          <n-descriptions label-placement="left" :column="1" bordered size="small">
            <n-descriptions-item :label="t('用户 ID')">
              <n-text code>{{ detail?.id ?? '—' }}</n-text>
            </n-descriptions-item>
            <n-descriptions-item :label="t('登录账号')">
              {{ detail?.username ?? '—' }}
            </n-descriptions-item>
            <n-descriptions-item :label="t('账号类型')">
              {{ accountKindLabel }}
            </n-descriptions-item>
          </n-descriptions>
          <n-form label-placement="left" :label-width="96" class="profile-form">
            <n-form-item :label="t('展示名称')">
              <n-input v-model:value="form.display_name" :placeholder="t('用于顶栏与头像旁展示')" />
            </n-form-item>
            <n-form-item :label="t('新密码')">
              <n-input
                v-model:value="form.password"
                type="password"
                show-password-on="click"
                :placeholder="t('留空则不修改')"
              />
            </n-form-item>
            <n-form-item :label="t('头像 URL')">
              <n-input
                v-model:value="form.avatar"
                clearable
                :placeholder="t('图片地址（https://…）')"
              />
            </n-form-item>
            <n-form-item :label="t('手机')">
              <n-input v-model:value="form.phone" clearable :placeholder="t('可选')" />
            </n-form-item>
            <n-form-item :label="t('邮箱')">
              <n-input v-model:value="form.email" clearable :placeholder="t('可选')" />
            </n-form-item>
          </n-form>
          <n-space>
            <n-button type="primary" :loading="saving" @click="submit">{{ t('保存') }}</n-button>
            <n-button @click="reload" :disabled="loading || saving">{{ t('重置') }}</n-button>
          </n-space>
        </n-space>
      </n-spin>
    </n-card>
  </div>
</template>

<script setup lang="ts">
import { t } from '@/i18n';

import { computed, onMounted, ref } from 'vue';
import {
  NAlert,
  NButton,
  NCard,
  NDescriptions,
  NDescriptionsItem,
  NForm,
  NFormItem,
  NInput,
  NSpace,
  NSpin,
  NText,
  useMessage,
} from 'naive-ui';
import type { AdminMe } from '@/api/admin';
import { fetchAdminMe, updateAdminMe } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';

const message = useMessage();
const auth = useAuthStore();
const loading = ref(false);
const saving = ref(false);
const detail = ref<AdminMe | null>(null);

const form = ref({
  display_name: '',
  password: '',
  avatar: '',
  phone: '',
  email: '',
});

const accountKindLabel = computed(() => {
  const k = detail.value?.account_kind;
  if (k === 'employee') return t('管理账号');

  return '—';
});

function applyDetail(m: AdminMe) {
  detail.value = m;
  form.value = {
    display_name: m.name?.trim() ?? '',
    password: '',
    avatar: typeof m.avatar === 'string' ? m.avatar : '',
    phone: typeof m.phone === 'string' ? m.phone : '',
    email: typeof m.email === 'string' ? m.email : '',
  };
}

async function reload() {
  loading.value = true;
  try {
    const me = await fetchAdminMe();
    applyDetail(me);
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('加载失败'));
  } finally {
    loading.value = false;
  }
}

async function submit() {
  saving.value = true;
  try {
    const body: {
      display_name?: string;
      password?: string;
      avatar?: string;
      phone?: string;
      email?: string;
    } = {};
    const name = form.value.display_name.trim();
    body.display_name = name;
    const pw = form.value.password.trim();
    if (pw) body.password = pw;
    const prevAv = typeof detail.value?.avatar === 'string' ? detail.value.avatar.trim() : '';
    const av = form.value.avatar.trim();
    if (av !== prevAv) body.avatar = av;
    const prevPh = typeof detail.value?.phone === 'string' ? detail.value.phone.trim() : '';
    const ph = form.value.phone.trim();
    if (ph !== prevPh) body.phone = ph;
    const prevEm = typeof detail.value?.email === 'string' ? detail.value.email.trim() : '';
    const em = form.value.email.trim();
    if (em !== prevEm) body.email = em;

    if (Object.keys(body).length === 0) {
      message.info(t('没有需要保存的更改'));
      return;
    }

    const updated = await updateAdminMe(body);
    applyDetail(updated);
    form.value.password = '';
    if (pw) {
      auth.logout();
      message.success(t('密码已修改，请重新登录'));
      window.location.assign('/login');
      return;
    }
    await auth.ensureMe(true);
    message.success(t('已保存'));
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('保存失败'));
  } finally {
    saving.value = false;
  }
}

onMounted(() => {
  void reload();
});
</script>

<style scoped>
.rbac-page {
  width: 100%;
}
.panel-card {
  width: 100%;
}
.profile-form {
  margin-top: 4px;
}
</style>
