<script setup lang="ts">
import { computed, h, onMounted } from 'vue';
import { t } from '@/i18n';
import { NButton, type DataTableColumns } from 'naive-ui';
import { dateTime } from '@/utils/format';
import { useProfileTokens, type PersonalToken } from '@/viewmodels/rbac/useProfileTokens';
const { rows, loading, name, days, creating, issued, load, create, revoke, copy } =
  useProfileTokens();
const columns = computed<DataTableColumns<PersonalToken>>(() => [
  { title: t('common.name'), key: 'name' },
  { title: t('token.expiresAt'), key: 'expires_at', render: (r) => dateTime(r.expires_at) },
  {
    title: t('token.lastUsedAt'),
    key: 'last_used_at',
    render: (r) => dateTime(r.last_used_at ?? 0),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 100,
    render: (r) =>
      r.revoked_at
        ? t('token.revoked')
        : h(NButton, { text: true, type: 'error', onClick: () => revoke(r) }, () =>
            t('token.revoke'),
          ),
  },
]);
onMounted(load);
</script>
<template>
  <n-card :title="t('token.title')" size="small" class="panel-card">
    <n-space vertical :size="12">
      <n-alert v-if="issued" type="success" :title="t('token.issued')" closable @close="issued = ''"
        ><n-space vertical :size="8"
          ><n-input readonly :value="issued" /><n-button size="small" secondary @click="copy">{{
            t('user.copy')
          }}</n-button></n-space
        ></n-alert
      >
      <n-space :wrap="true"
        ><n-input
          v-model:value="name"
          :maxlength="64"
          :placeholder="t('token.namePlaceholder')"
          style="width: 220px"
        /><n-input-number
          v-model:value="days"
          :min="1"
          :max="365"
          clearable
          :placeholder="t('token.days')"
          style="width: 160px"
          ><template #suffix>{{ t('token.daysUnit') }}</template></n-input-number
        ><n-button type="primary" :loading="creating" @click="create">{{
          t('token.create')
        }}</n-button></n-space
      >
      <n-data-table :columns="columns" :data="rows" :loading="loading" size="small" />
    </n-space>
  </n-card>
</template>
