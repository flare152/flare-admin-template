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
      <ProfilePreferencesCard />
    </template>
  </div>
</template>

<script setup lang="ts">
import { t } from '@/i18n';
import { onMounted } from 'vue';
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
} from 'naive-ui';
import ProfileMfaCard from '@/components/rbac/ProfileMfaCard.vue';
import ProfileTokensCard from '@/components/rbac/ProfileTokensCard.vue';
import ProfilePreferencesCard from '@/components/rbac/ProfilePreferencesCard.vue';
import { useMyProfile } from '@/viewmodels/rbac/useMyProfile';
const { auth, loading, saving, detail, form, accountKindLabel, reload, submit } = useMyProfile();
onMounted(reload);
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
