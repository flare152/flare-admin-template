<script setup lang="ts">
import { t, localizedText } from '@/i18n';
import { computed, h, onMounted, reactive } from 'vue';
import { NButton, NSpace, NTag, NIcon, type DataTableColumns } from 'naive-ui';
import { BookOutline, SearchOutline } from '@vicons/ionicons5';
import { dateTime } from '@/utils/format';
import ListPage from '@/components/ListPage/ListPage.vue';
import DictionaryCategoryPanel from '@/components/dictionary/DictionaryCategoryPanel.vue';
import DictionaryPreview from '@/components/dictionary/DictionaryPreview.vue';
import DictionaryEditor from '@/components/dictionary/DictionaryEditor.vue';
import DictionaryCategoryModal from '@/components/dictionary/DictionaryCategoryModal.vue';
import { useDictionaries, type Dictionary } from '@/viewmodels/system/useDictionaries';
const vm = useDictionaries(),
  model = reactive(vm);
const {
  data,
  total,
  page,
  keyword,
  loading,
  error,
  canCreate,
  canUpdate,
  canDelete,
  categoryOptions,
  currentCategory,
  load,
  search,
  selectPreview,
  edit,
  remove,
} = vm;
const cols = computed<DataTableColumns<Dictionary>>(() => [
  {
    title: t('dictionary.dictionary'),
    key: 'name',
    minWidth: 220,
    render: (r) =>
      h('div', { class: 'dictionary-name' }, [
        h('span', { class: 'dictionary-symbol' }, h(NIcon, { component: BookOutline })),
        h('div', {}, [
          h(NButton, { text: true, onClick: () => selectPreview(r) }, () =>
            localizedText(r.name, r.name_i18n),
          ),
          h('div', { class: 'mono dictionary-code' }, r.code),
        ]),
      ]),
  },
  {
    title: t('dictionary.category'),
    key: 'category_id',
    minWidth: 110,
    render: (r) =>
      categoryOptions.value.find((c) => c.value === r.category_id)?.label ||
      t('dictionary.uncategorized'),
  },
  { title: t('dictionary.options'), key: 'item_count', width: 70 },
  {
    title: t('common.status'),
    key: 'is_active',
    width: 80,
    render: (r) =>
      h(
        NTag,
        { type: r.is_active ? 'success' : 'default', bordered: false, size: 'small', round: true },
        () => (r.is_active ? t('common.enabled') : t('common.disabled')),
      ),
  },
  {
    title: t('common.updatedAt'),
    key: 'updated_at',
    minWidth: 172,
    render: (r) => dateTime(r.updated_at),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    width: 190,
    render: (r) =>
      h(NSpace, {}, () => [
        h(NButton, { text: true, type: 'primary', onClick: () => selectPreview(r) }, () =>
          t('dictionary.preview'),
        ),
        h(NButton, { text: true, type: 'primary', onClick: () => edit(r) }, () =>
          canUpdate.value ? t('common.edit') : t('common.view'),
        ),
        canDelete.value
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () =>
              t('common.delete'),
            )
          : null,
      ]),
  },
]);
onMounted(load);
</script>
<template>
  <section class="page table-page dictionary-page" :aria-label="t('dictionary.title')">
    <n-alert v-if="error" type="error" style="margin-bottom: 16px"
      >{{ error }} <n-button text @click="load">{{ t('common.reload') }}</n-button></n-alert
    >
    <div class="panel dictionary-workspace">
      <DictionaryCategoryPanel :vm="model" />
      <div class="dictionary-main">
        <ListPage
          class="dictionary-table"
          :loading="loading"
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
              :placeholder="t('dictionary.searchPlaceholder')"
              :aria-label="t('dictionary.search')"
              @keyup.enter="search"
              ><template #prefix><n-icon :component="SearchOutline" /></template></n-input
          ></template>
          <template #actions
            ><n-button v-if="canCreate" type="primary" @click="edit()">{{
              t('dictionary.createWithIcon')
            }}</n-button></template
          >
          <template #table
            ><n-data-table
              flex-height
              :columns="cols"
              :data="data"
              :bordered="false"
              :scroll-x="792"
              :row-key="(row: Dictionary) => row.id"
              ><template #empty
                ><n-empty :description="t('dictionary.empty')"
                  ><template #extra>{{ t('dictionary.emptyHelp') }}</template></n-empty
                ></template
              ></n-data-table
            >
          </template>
          <template #pagination
            ><span class="list-total"
              >{{ currentCategory }} · {{ t('common.total', { count: total }) }}</span
            ><n-pagination
              v-model:page="page"
              :item-count="total"
              :page-size="20"
              :page-slot="5"
              @update:page="load"
          /></template>
        </ListPage>
      </div>
    </div>
  </section>
  <DictionaryPreview :vm="model" />
  <DictionaryEditor :vm="model" />
  <DictionaryCategoryModal :vm="model" />
</template>
<style scoped src="@/components/dictionary/dictionary.css"></style>
