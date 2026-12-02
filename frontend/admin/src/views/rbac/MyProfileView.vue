<template>
  <div class="rbac-page">
    <n-card :title="t('navigation.profile')" size="small" :bordered="true" class="panel-card">
      <n-spin :show="loading">
        <n-space vertical :size="16" style="max-width: 560px">
          <n-alert v-if="auth.mustChangePassword" type="warning" :bordered="false">
            {{ t('profile.mustChangePassword') }}
          </n-alert>
          <n-alert v-else type="info" :bordered="false">
            {{ t('profile.description') }}
          </n-alert>
          <n-descriptions label-placement="left" :column="1" bordered size="small">
            <n-descriptions-item :label="t('profile.userId')">
              <n-text code>{{ detail?.id ?? '—' }}</n-text>
            </n-descriptions-item>
            <n-descriptions-item :label="t('user.account')">
              {{ detail?.username ?? '—' }}
            </n-descriptions-item>
            <n-descriptions-item :label="t('profile.accountType')">
              {{ accountKindLabel }}
            </n-descriptions-item>
          </n-descriptions>
          <n-form label-placement="left" :label-width="96" class="profile-form">
            <n-form-item :label="t('profile.displayName')">
              <n-input
                v-model:value="form.display_name"
                :placeholder="t('profile.displayNameHelp')"
              />
            </n-form-item>
            <n-form-item :label="t('user.newPassword')">
              <n-input
                v-model:value="form.password"
                type="password"
                show-password-on="click"
                :placeholder="t('profile.keepUnchanged')"
              />
            </n-form-item>
            <n-form-item :label="t('profile.currentPassword')">
              <n-input
                v-model:value="form.current_password"
                type="password"
                show-password-on="click"
                :placeholder="t('profile.currentPasswordHelp')"
              />
            </n-form-item>
            <n-form-item :label="t('user.avatarUrl')">
              <n-input
                v-model:value="form.avatar"
                clearable
                :placeholder="t('profile.avatarPlaceholder')"
              />
            </n-form-item>
            <n-form-item :label="t('user.phone')">
              <n-input v-model:value="form.phone" clearable :placeholder="t('common.optional')" />
            </n-form-item>
            <n-form-item :label="t('user.email')">
              <n-input v-model:value="form.email" clearable :placeholder="t('common.optional')" />
            </n-form-item>
          </n-form>
          <n-space>
            <n-button type="primary" :loading="saving" @click="submit">{{
              t('common.save')
            }}</n-button>
            <n-button @click="reload" :disabled="loading || saving">{{
              t('common.reset')
            }}</n-button>
          </n-space>
        </n-space>
      </n-spin>
    </n-card>
    <template v-if="!auth.mustChangePassword">
      <ProfileMfaCard />
      <ProfileTokensCard />
    </template>
  </div>
</template>

<script setup lang="ts">
import { notifyError } from '@/api/errors';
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
import type { AdminMe, ProfileUpdate } from '@/api/admin';
import { fetchAdminMe, updateAdminMe } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';
import ProfileMfaCard from './ProfileMfaCard.vue';
import ProfileTokensCard from './ProfileTokensCard.vue';

const message = useMessage();
const auth = useAuthStore();
const loading = ref(false);
const saving = ref(false);
const detail = ref<AdminMe | null>(null);

const form = ref({
  display_name: '',
  password: '',
  current_password: '',
  avatar: '',
  phone: '',
  email: '',
});

const accountKindLabel = computed(() => {
  const k = detail.value?.account_kind;
  if (k === 'employee') return t('profile.administrator');

  return '—';
});

function applyDetail(m: AdminMe) {
  detail.value = m;
  form.value = {
    display_name: m.name?.trim() ?? '',
    password: '',
    current_password: '',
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
    notifyError(e, message.error);
  } finally {
    loading.value = false;
  }
}

async function submit() {
  saving.value = true;
  try {
    const body: ProfileUpdate = { display_name: form.value.display_name.trim() };
    const pw = form.value.password.trim();
    const current = form.value.current_password;
    const prevEm = detail.value?.email?.trim() ?? '';
    const em = form.value.email.trim();
    // A new password or recovery email must be confirmed with the current password.
    if ((pw || em !== prevEm) && !current) {
      message.warning(t('profile.currentPasswordRequired'));
      return;
    }
    if (pw) body.password = pw;
    if (current) body.current_password = current;
    const prevAv = detail.value?.avatar?.trim() ?? '';
    const av = form.value.avatar.trim();
    if (av !== prevAv) body.avatar = av || null;
    const prevPh = detail.value?.phone?.trim() ?? '';
    const ph = form.value.phone.trim();
    if (ph !== prevPh) body.phone = ph || null;
    if (em !== prevEm) body.email = em || null;

    if (!body.display_name) {
      message.warning(t('profile.displayNameHelp'));
      return;
    }

    const updated = await updateAdminMe(body);
    applyDetail(updated);
    form.value.password = '';
    if (pw) {
      auth.logout();
      message.success(t('profile.passwordChanged'));
      window.location.assign('/login');
      return;
    }
    await auth.ensureMe(true);
    message.success(t('common.saved'));
  } catch (e: unknown) {
    notifyError(e, message.error);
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
.rbac-page {
  display: grid;
  gap: 16px;
}
.panel-card {
  width: 100%;
}
.profile-form {
  margin-top: 4px;
}
</style>
