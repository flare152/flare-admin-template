<script setup lang="ts">
import { notifyError } from '@/api/errors';
import { computed, h, onMounted, ref } from 'vue';
import { t } from '@/i18n';
import { NButton, useDialog, useMessage, type DataTableColumns } from 'naive-ui';
import { createMyToken, listMyTokens, revokeMyToken, type PersonalToken } from '@/api/admin';
import { dateTime } from '@/api/system';
const message = useMessage(),
  dialog = useDialog();
const rows = ref<PersonalToken[]>([]),
  loading = ref(false),
  name = ref(''),
  days = ref<number | null>(90),
  creating = ref(false),
  /** The secret is returned once; it is only kept until the user dismisses it. */
  issued = ref('');
async function load() {
  loading.value = true;
  try {
    rows.value = await listMyTokens();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    loading.value = false;
  }
}
async function create() {
  if (!name.value.trim()) return message.warning(t('token.nameRequired'));
  creating.value = true;
  try {
    issued.value = (await createMyToken(name.value.trim(), days.value)).token;
    name.value = '';
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    creating.value = false;
  }
}
function revoke(row: PersonalToken) {
  dialog.warning({
    title: t('token.revoke'),
    content: t('token.revokeConfirmation', { name: row.name }),
    positiveText: t('token.revoke'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await revokeMyToken(row.id);
        await load();
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
async function copy() {
  try {
    await navigator.clipboard.writeText(issued.value);
    message.success(t('user.copied'));
  } catch {
    message.error(t('user.copyFailed'));
  }
}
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
