<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { computed, h, onMounted, ref } from 'vue';
import { t } from '@/i18n';
import { NButton, NSpace, NTag, useMessage, type DataTableColumns } from 'naive-ui';
import ListPage from '@/components/ListPage/ListPage.vue';
import { dateTime } from '@/api/system';
import {
  deleteNotice,
  listNotices,
  saveNotice,
  type Notice,
  type NoticeInput,
  type NoticeLevel,
} from '@/api/notices';
import { useAuditReason } from '@/composables/useAuditReason';
import { useAuthStore } from '@/stores/auth';
const PAGE_SIZE = 20;
const auth = useAuthStore(),
  message = useMessage(),
  confirmWithReason = useAuditReason();
const rows = ref<Notice[]>([]),
  total = ref(0),
  page = ref(1),
  keyword = ref(''),
  loading = ref(false),
  error = ref(''),
  show = ref(false),
  saving = ref(false),
  editing = ref<Notice>();
const canWrite = computed(() => auth.hasButton('admin:notices:write'));
const blank = () => ({
  title: '',
  body: '',
  level: 'info' as NoticeLevel,
  /** Comma or space separated employee IDs; empty means everyone. */
  audience: '',
  starts_at: null as number | null,
  ends_at: null as number | null,
  is_active: true,
});
const form = ref(blank());
const levels = computed(() =>
  (['info', 'warning', 'critical'] as const).map((value) => ({
    value,
    label: t(`notice.level.${value}`),
  })),
);
const levelTag = (level: NoticeLevel) =>
  level === 'critical' ? 'error' : level === 'warning' ? 'warning' : 'info';
async function load() {
  loading.value = true;
  error.value = '';
  try {
    const result = await listNotices(page.value, PAGE_SIZE, keyword.value.trim() || undefined);
    rows.value = result.items;
    total.value = result.total;
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
function search() {
  page.value = 1;
  void load();
}
function edit(row?: Notice) {
  editing.value = row;
  form.value = row
    ? {
        title: row.title,
        body: row.body,
        level: row.level,
        audience: row.audience === '*' ? '' : row.audience.join(', '),
        starts_at: row.starts_at,
        ends_at: row.ends_at,
        is_active: row.is_active,
      }
    : blank();
  show.value = true;
}
async function save() {
  const f = form.value;
  const ids = f.audience.split(/[\s,]+/).filter(Boolean);
  if (!f.title.trim()) return message.warning(t('notice.titleRequired'));
  if (ids.some((id) => !/^[0-9]{1,20}$/.test(id)))
    return message.warning(t('notice.audienceInvalid'));
  const input: NoticeInput = {
    title: f.title.trim(),
    body: f.body,
    level: f.level,
    audience: ids.length ? ids : '*',
    starts_at: f.starts_at,
    ends_at: f.ends_at,
    is_active: f.is_active,
  };
  saving.value = true;
  try {
    await saveNotice(input, editing.value?.id);
    show.value = false;
    message.success(t('common.saved'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
function remove(row: Notice) {
  confirmWithReason(
    t('common.delete'),
    t('notice.deleteConfirmation', { name: row.title }),
    async (reason) => {
      await deleteNotice(row.id, reason);
      message.success(t('common.deleted'));
      await load();
    },
  );
}
const columns = computed<DataTableColumns<Notice>>(() => [
  { title: t('notice.titleField'), key: 'title', minWidth: 180, ellipsis: { tooltip: true } },
  {
    title: t('notice.levelField'),
    key: 'level',
    width: 100,
    render: (r) =>
      h(NTag, { type: levelTag(r.level), bordered: false }, () => t(`notice.level.${r.level}`)),
  },
  {
    title: t('notice.audience'),
    key: 'audience',
    width: 140,
    render: (r) =>
      r.audience === '*'
        ? t('notice.everyone')
        : t('notice.employees', { count: r.audience.length }),
  },
  {
    title: t('notice.startsAt'),
    key: 'starts_at',
    width: 170,
    render: (r) => dateTime(r.starts_at ?? 0),
  },
  {
    title: t('notice.endsAt'),
    key: 'ends_at',
    width: 170,
    render: (r) => dateTime(r.ends_at ?? 0),
  },
  {
    title: t('common.status'),
    key: 'is_active',
    width: 90,
    render: (r) => (r.is_active ? t('common.enabled') : t('common.disabled')),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 140,
    render: (r) =>
      canWrite.value
        ? h(NSpace, { size: 8 }, () => [
            h(NButton, { text: true, type: 'primary', onClick: () => edit(r) }, () =>
              t('common.edit'),
            ),
            h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () =>
              t('common.delete'),
            ),
          ])
        : '—',
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page" :aria-label="t('notice.title')">
    <ListPage
      :loading="loading"
      :error="error"
      @search="search"
      @reset="
        keyword = '';
        search();
      "
    >
      <template #search
        ><n-input
          v-model:value="keyword"
          clearable
          :placeholder="t('notice.searchPlaceholder')"
          @keyup.enter="search"
      /></template>
      <template #actions
        ><n-button v-if="canWrite" type="primary" @click="edit()">{{
          t('notice.create')
        }}</n-button></template
      >
      <template #table
        ><n-data-table
          flex-height
          :columns="columns"
          :data="rows"
          :bordered="false"
          :scroll-x="900"
      /></template>
      <template #pagination
        ><span class="list-total">{{ t('common.total', { count: total }) }}</span
        ><n-pagination
          v-model:page="page"
          :item-count="total"
          :page-size="PAGE_SIZE"
          :page-slot="5"
          @update:page="load"
      /></template>
    </ListPage>
  </section>
  <n-modal
    v-model:show="show"
    preset="card"
    :title="editing ? t('notice.edit') : t('notice.create')"
    style="width: min(640px, 95vw)"
    ><n-form label-placement="top"
      ><n-form-item :label="t('notice.titleField')"
        ><n-input v-model:value="form.title" :maxlength="120" show-count /></n-form-item
      ><n-form-item :label="t('notice.body')"
        ><n-input
          v-model:value="form.body"
          type="textarea"
          :maxlength="4000"
          :autosize="{ minRows: 3, maxRows: 8 }" /></n-form-item
      ><n-form-item :label="t('notice.levelField')"
        ><n-select v-model:value="form.level" :options="levels" /></n-form-item
      ><n-form-item :label="t('notice.audience')"
        ><n-input v-model:value="form.audience" :placeholder="t('notice.audiencePlaceholder')"
      /></n-form-item>
      <n-grid :cols="2" :x-gap="12"
        ><n-form-item-gi :label="t('notice.startsAt')"
          ><n-date-picker
            v-model:value="form.starts_at"
            type="datetime"
            clearable /></n-form-item-gi
        ><n-form-item-gi :label="t('notice.endsAt')"
          ><n-date-picker v-model:value="form.ends_at" type="datetime" clearable /></n-form-item-gi
      ></n-grid>
      <n-form-item :label="t('common.enabled')"
        ><n-switch v-model:value="form.is_active" /></n-form-item
    ></n-form>
    <template #footer
      ><n-space justify="end"
        ><n-button @click="show = false">{{ t('common.cancel') }}</n-button
        ><n-button type="primary" :loading="saving" @click="save">{{
          t('common.save')
        }}</n-button></n-space
      ></template
    ></n-modal
  >
</template>
