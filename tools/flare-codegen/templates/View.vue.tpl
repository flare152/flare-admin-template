<script setup lang="ts">
import { computed, h, onMounted } from 'vue';
import { t } from '@/i18n';
import { @@imports@@ type DataTableColumns } from 'naive-ui';
import { dateTime } from '@/utils/format';
import ListPage from '@/components/ListPage/ListPage.vue';
import { use@@Resources@@, type @@Entity@@Record } from '@/viewmodels/@@name@@/use@@Resources@@';
const title = computed(() => t('@@name@@.title'));
const { rows, total, page, keyword, loading, error, show, saving, editing, form, canCreate, canUpdate, canDelete, load, search, edit, save, remove } = use@@Resources@@();
const columns = computed<DataTableColumns<@@Entity@@Record>>(() => [
  { title: t('common.code'), key: 'code', minWidth: 140, render: (row) => h('span', { class: 'mono' }, row.code) },
  { title: t('common.name'), key: 'name', minWidth: 160 },
@@columns@@
  { title: t('common.updatedAt'), key: 'updated_at', minWidth: 180, render: (row) => dateTime(row.updated_at) },
  {
    title: t('common.actions'),
    key: 'actions',
    fixed: 'right',
    width: 120,
    render: (row) =>
      h(NSpace, {}, () => [
        canUpdate.value ? h(NButton, { text: true, type: 'primary', onClick: () => edit(row) }, () => t('common.edit')) : null,
        canDelete.value ? h(NButton, { text: true, type: 'error', onClick: () => remove(row) }, () => t('common.delete')) : null,
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <ListPage :aria-label="title" :loading="loading" :error="error" @search="search" @reset="keyword = ''; search();">
    <template #search><n-input v-model:value="keyword" :placeholder="t('record.searchPlaceholder')" :aria-label="t('common.search')" clearable @keyup.enter="search" /></template>
    <template #search-actions><n-button type="primary" :loading="loading" @click="search">{{ t('common.search') }}</n-button><n-button @click="keyword = ''; search();">{{ t('common.reset') }}</n-button><n-button quaternary :disabled="loading" @click="load">{{ t('common.refresh') }}</n-button></template>
    <template #actions><n-button v-if="canCreate" type="primary" @click="edit()">{{ t('common.create') }}</n-button></template>
    <template #table><n-data-table :columns="columns" :data="rows" flex-height :scroll-x="@@scroll@@" :bordered="false" :row-key="(row) => row.id"><template #empty><n-empty :description="t('file.empty')" /></template></n-data-table></template>
    <template #pagination><span class="list-total">{{ t('common.total', { count: total }) }}</span><n-pagination v-model:page="page" :item-count="total" :page-size="20" :page-slot="5" @update:page="load" /></template>
  </ListPage>
  <n-modal v-model:show="show" preset="card" :title="editing ? t('record.edit') : t('record.createTitle')" :mask-closable="!saving" :closable="!saving" :close-on-esc="!saving" style="width: min(600px, 94vw)">
    <n-form label-placement="top" :disabled="saving" @submit.prevent="save">
      <n-form-item :label="t('common.code')" required><n-input v-model:value="form.code" maxlength="64" :placeholder="t('record.codePlaceholder')" /></n-form-item>
      <n-form-item :label="t('common.name')" required><n-input v-model:value="form.name" maxlength="128" :placeholder="t('record.namePlaceholder')" /></n-form-item>
@@form_fields@@
      <n-space justify="end"><n-button :disabled="saving" @click="show = false">{{ t('common.cancel') }}</n-button><n-button type="primary" attr-type="submit" :loading="saving">{{ t('common.save') }}</n-button></n-space>
    </n-form>
  </n-modal>
</template>
