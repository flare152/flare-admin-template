<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import { t, localizedText } from '@/i18n';

import { ref, computed, h, onMounted } from 'vue';
import {
  NButton,
  NSpace,
  NTag,
  NIcon,
  useMessage,
  useDialog,
  type DataTableColumns,
} from 'naive-ui';
import { BookOutline, FolderOpenOutline, AddOutline, SearchOutline } from '@vicons/ionicons5';
import {
  systemGet,
  systemSave,
  systemDelete,
  dateTime,
  type Dictionary,
  type DictionaryCategory,
  type Page,
} from '@/api/system';
import TranslationFields from '@/components/TranslationFields.vue';
import DictionarySelect from '@/components/DictionarySelect.vue';
import ListPage from '@/components/ListPage/ListPage.vue';
import { useAuthStore } from '@/stores/auth';
const auth = useAuthStore(),
  message = useMessage(),
  dialog = useDialog();
const data = ref<Dictionary[]>([]),
  categories = ref<DictionaryCategory[]>([]),
  total = ref(0),
  page = ref(1),
  keyword = ref(''),
  category = ref('all');
const loading = ref(false),
  saving = ref(false),
  error = ref(''),
  show = ref(false),
  editing = ref('');
const preview = ref<Dictionary | null>(null),
  previewValue = ref<string | string[] | null>(null),
  previewVersion = ref(0);
const blank = () => ({
  code: '',
  name: '',
  name_i18n: {} as Record<string, string> | undefined,
  category_id: null as string | null,
  description: '',
  description_i18n: {} as Record<string, string> | undefined,
  is_active: true,
  items: [] as Dictionary['items'],
});
const form = ref(blank());
const canEdit = computed(() =>
  auth.hasButton(editing.value ? 'admin:dictionaries:update' : 'admin:dictionaries:create'),
);
const categoryOptions = computed(() =>
  categories.value.map((c) => ({ label: localizedText(c.name, c.name_i18n), value: c.id })),
);
const filterOptions = computed(() => [
  { label: t('dictionary.all'), value: 'all' },
  { label: t('dictionary.uncategorized'), value: 'uncategorized' },
  ...categoryOptions.value,
]);
const currentCategory = computed(
  () => filterOptions.value.find((c) => c.value === category.value)?.label || t('dictionary.all'),
);
let request = 0;
async function load() {
  const current = ++request;
  loading.value = true;
  error.value = '';
  try {
    const [result, groups] = await Promise.all([
      systemGet<Page<Dictionary>>('/dictionaries', {
        page: page.value,
        keyword: keyword.value,
        category_id: !['all', 'uncategorized'].includes(category.value)
          ? category.value
          : undefined,
        uncategorized: category.value === 'uncategorized',
      }),
      systemGet<DictionaryCategory[]>('/dictionary-categories'),
    ]);
    if (current !== request) return;
    data.value = result.items;
    total.value = result.total;
    categories.value = groups;
    if (page.value > 1 && !result.items.length) {
      page.value--;
      await load();
    }
  } catch (e) {
    if (current === request) error.value = errorMessage(e);
  } finally {
    if (current === request) loading.value = false;
  }
}
function filter(value: string) {
  category.value = value;
  page.value = 1;
  preview.value = null;
  void load();
}
function search() {
  page.value = 1;
  void load();
}
const previewShow = ref(false);
function selectPreview(row: Dictionary) {
  previewShow.value = true;
  preview.value = row;
  previewValue.value = null;
  previewVersion.value++;
}
async function edit(row?: Dictionary) {
  editing.value = row?.id || '';
  try {
    form.value = row
      ? { ...blank(), ...(await systemGet<Dictionary>('/dictionaries/' + row.id)) }
      : {
          ...blank(),
          category_id: categoryOptions.value.some((c) => c.value === category.value)
            ? category.value
            : null,
        };
    show.value = true;
  } catch (e) {
    notifyError(e, message.error);
  }
}
async function save() {
  saving.value = true;
  try {
    const saved = await systemSave<Dictionary>('/dictionaries', form.value, editing.value);
    show.value = false;
    message.success(t('dictionary.saved'));
    if (preview.value?.id === saved.id) selectPreview(saved);
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    saving.value = false;
  }
}
function remove(row: Dictionary) {
  dialog.warning({
    title: t('dictionary.deleteTitle'),
    content: t('dictionary.deleteConfirmation', { name: localizedText(row.name, row.name_i18n) }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await systemDelete('/dictionaries', row.id);
        if (preview.value?.id === row.id) preview.value = null;
        await load();
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
const categoryShow = ref(false),
  categoryEditing = ref(''),
  categorySaving = ref(false);
const categoryForm = ref({
  code: '',
  name: '',
  name_i18n: {} as Record<string, string>,
  sort_order: 0,
});
function editCategory(row?: DictionaryCategory) {
  categoryEditing.value = row?.id || '';
  categoryForm.value = {
    code: row?.code || '',
    name: row?.name || '',
    name_i18n: row?.name_i18n ?? {},
    sort_order: row?.sort_order || 0,
  };
  categoryShow.value = true;
}
async function saveCategory() {
  categorySaving.value = true;
  try {
    await systemSave('/dictionary-categories', categoryForm.value, categoryEditing.value);
    categoryShow.value = false;
    message.success(t('dictionary.categorySaved'));
    await load();
  } catch (e) {
    notifyError(e, message.error);
  } finally {
    categorySaving.value = false;
  }
}
function deleteCategory(row: DictionaryCategory) {
  dialog.warning({
    title: t('dictionary.deleteCategoryTitle'),
    content: t('dictionary.deleteCategoryConfirmation', {
      name: localizedText(row.name, row.name_i18n),
    }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await systemDelete('/dictionary-categories', row.id);
        if (category.value === row.id) category.value = 'all';
        await load();
      } catch (e) {
        notifyError(e, message.error);
        return false;
      }
    },
  });
}
const selectedGroup = computed(() => categories.value.find((c) => c.id === category.value));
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
          auth.hasButton('admin:dictionaries:update') ? t('common.edit') : t('common.view'),
        ),
        auth.hasButton('admin:dictionaries:delete')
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
      <aside class="category-panel">
        <div class="category-heading">
          <span><n-icon :component="FolderOpenOutline" /> {{ t('dictionary.categories') }}</span
          ><n-button
            v-if="auth.hasButton('admin:dictionaries:create')"
            quaternary
            circle
            size="small"
            :aria-label="t('dictionary.createCategory')"
            @click="editCategory()"
            ><n-icon :component="AddOutline"
          /></n-button>
        </div>
        <div class="category-mobile">
          <n-select
            :value="category"
            :options="filterOptions"
            :aria-label="t('dictionary.filterCategory')"
            @update:value="filter"
          />
        </div>
        <nav class="category-list" :aria-label="t('dictionary.categories')">
          <button :class="{ active: category === 'all' }" @click="filter('all')">
            <span>{{ t('dictionary.all') }}</span
            ><n-icon :component="BookOutline" />
          </button>
          <button
            :class="{ active: category === 'uncategorized' }"
            @click="filter('uncategorized')"
          >
            <span>{{ t('dictionary.uncategorized') }}</span
            ><span>—</span>
          </button>
          <div class="category-divider">
            {{ t('dictionary.customCategories') }} <span>{{ categories.length }}</span>
          </div>
          <button
            v-for="c in categories"
            :key="c.id"
            :class="{ active: category === c.id }"
            @click="filter(c.id)"
          >
            <span>{{ localizedText(c.name, c.name_i18n) }}</span
            ><span class="category-count">{{ c.dictionary_count }}</span>
          </button>
          <p v-if="!categories.length" class="category-hint">
            {{
              auth.hasButton('admin:dictionaries:create')
                ? t('dictionary.categoryHelp')
                : t('dictionary.noCategories')
            }}
          </p>
        </nav>
        <div v-if="selectedGroup" class="category-actions">
          <span class="mono">{{ selectedGroup.code }}</span
          ><n-space
            ><n-button
              v-if="auth.hasButton('admin:dictionaries:update')"
              text
              size="tiny"
              @click="editCategory(selectedGroup)"
              >{{ t('dictionary.editCategory') }}</n-button
            ><n-button
              v-if="auth.hasButton('admin:dictionaries:delete')"
              text
              size="tiny"
              type="error"
              @click="deleteCategory(selectedGroup)"
              >{{ t('dictionary.deleteCategoryTitle') }}</n-button
            ></n-space
          >
        </div>
      </aside>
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
            ><n-button
              v-if="auth.hasButton('admin:dictionaries:create')"
              type="primary"
              @click="edit()"
              >{{ t('dictionary.createWithIcon') }}</n-button
            ></template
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
  <n-modal
    v-model:show="previewShow"
    preset="card"
    :title="
      t('dictionary.previewTitle', { name: localizedText(preview?.name ?? '', preview?.name_i18n) })
    "
    style="width: min(440px, 94vw)"
  >
    <template v-if="preview">
      <p
        v-if="preview.description || Object.keys(preview.description_i18n ?? {}).length"
        class="preview-description"
      >
        {{ localizedText(preview.description, preview.description_i18n) }}
      </p>
      <p class="preview-description">{{ t('dictionary.previewHelp') }}</p>
      <DictionarySelect
        v-if="preview.is_active"
        :key="previewVersion"
        v-model:value="previewValue"
        :dictionary-code="preview.code"
        :aria-label="
          localizedText(preview.name, preview.name_i18n) + t('dictionary.previewSelection')
        "
      />
      <n-alert v-else type="info">{{ t('dictionary.disabledHelp') }}</n-alert>
      <p class="preview-description">
        {{ t('dictionary.storedValuePrefix')
        }}<code>{{ previewValue ?? t('dictionary.notSelected') }}</code>
      </p>
    </template>
  </n-modal>
  <n-drawer v-model:show="show" width="min(760px, 100vw)" :mask-closable="!saving">
    <n-drawer-content :title="editing ? t('dictionary.details') : t('dictionary.create')" closable>
      <n-form label-placement="top" :disabled="!canEdit || saving">
        <n-grid cols="1 540:2" :x-gap="18"
          ><n-form-item-gi :label="t('dictionary.name')" required
            ><n-input
              v-model:value="form.name"
              maxlength="128"
              :placeholder="t('dictionary.namePlaceholder')" /></n-form-item-gi
          ><n-form-item-gi :label="t('dictionary.code')" required
            ><n-input
              v-model:value="form.code"
              :placeholder="t('dictionary.codePlaceholder')"
              maxlength="64" /></n-form-item-gi
        ></n-grid>
        <TranslationFields
          v-model:value="form.name_i18n"
          :label="t('dictionary.nameTranslations')"
          :disabled="!canEdit || saving"
        />
        <n-form-item :label="t('dictionary.categoryLabel')"
          ><n-select
            v-model:value="form.category_id"
            :options="categoryOptions"
            clearable
            filterable
            :placeholder="t('dictionary.uncategorized')"
        /></n-form-item>
        <n-form-item :label="t('dictionary.description')"
          ><n-input
            v-model:value="form.description"
            type="textarea"
            maxlength="1000"
            :autosize="{ minRows: 2, maxRows: 4 }"
            :placeholder="t('dictionary.descriptionPlaceholder')"
        /></n-form-item>
        <TranslationFields
          v-model:value="form.description_i18n"
          :label="t('dictionary.descriptionTranslations')"
          :max-length="1000"
          multiline
          :disabled="!canEdit || saving"
        />
        <n-form-item :label="t('dictionary.enable')"
          ><n-switch v-model:value="form.is_active"
        /></n-form-item>
        <n-divider>{{
          t('dictionary.optionsCount', { count: form.items.length, limit: 200 })
        }}</n-divider>
        <p class="item-help">
          {{ t('dictionary.optionsHelp') }}
        </p>
        <div class="dictionary-item-scroll">
          <div class="dictionary-item-head">
            <span>{{ t('dictionary.displayLabel') }}</span
            ><span>{{ t('dictionary.storedValue') }}</span
            ><span>{{ t('common.sortOrder') }}</span
            ><span>{{ t('common.enabled') }}</span
            ><span></span>
          </div>
          <div v-for="(item, index) in form.items" :key="index" class="dictionary-item-row">
            <div>
              <n-input
                v-model:value="item.label"
                :placeholder="t('dictionary.labelPlaceholder')"
                maxlength="128"
                :aria-label="t('dictionary.label')"
              /><TranslationFields
                v-model:value="item.label_i18n"
                :label="t('dictionary.optionTranslations')"
                :disabled="!canEdit || saving"
              />
            </div>
            <n-input
              v-model:value="item.value"
              :placeholder="t('dictionary.valuePlaceholder')"
              maxlength="128"
              :aria-label="t('dictionary.value')"
            /><n-input-number
              :value="item.sort_order"
              :min="-2147483648"
              :max="2147483647"
              :precision="0"
              :show-button="false"
              :aria-label="t('common.sortOrder')"
              @update:value="(v: number | null) => (item.sort_order = v ?? 0)"
            /><n-switch v-model:value="item.is_active" :aria-label="t('common.enabled')" /><n-button
              quaternary
              :disabled="!canEdit || saving"
              :aria-label="t('dictionary.removeOption')"
              @click="form.items.splice(index, 1)"
              >×</n-button
            >
          </div>
        </div>
        <n-button
          v-if="canEdit"
          dashed
          block
          :disabled="saving || form.items.length >= 200"
          @click="
            form.items.push({
              label: '',
              label_i18n: {},
              value: '',
              sort_order: form.items.length,
              is_active: true,
            })
          "
          >{{ t('dictionary.addOption') }}</n-button
        >
      </n-form>
      <template #footer
        ><n-space
          ><n-button :disabled="saving" @click="show = false">{{ t('common.cancel') }}</n-button
          ><n-button v-if="canEdit" type="primary" :loading="saving" @click="save">{{
            t('dictionary.save')
          }}</n-button></n-space
        ></template
      >
    </n-drawer-content>
  </n-drawer>
  <n-modal
    v-model:show="categoryShow"
    preset="card"
    :title="categoryEditing ? t('dictionary.editCategory') : t('dictionary.createCategory')"
    style="width: min(460px, 94vw)"
    :mask-closable="!categorySaving"
  >
    <n-form label-placement="top" :disabled="categorySaving"
      ><n-form-item :label="t('dictionary.categoryName')" required
        ><n-input
          v-model:value="categoryForm.name"
          maxlength="128"
          :placeholder="t('dictionary.categoryNamePlaceholder')" /></n-form-item
      ><TranslationFields
        v-model:value="categoryForm.name_i18n"
        :label="t('dictionary.categoryTranslations')"
        :disabled="categorySaving" /><n-form-item :label="t('dictionary.categoryCode')" required
        ><n-input
          v-model:value="categoryForm.code"
          maxlength="64"
          :placeholder="t('dictionary.categoryCodePlaceholder')" /></n-form-item
      ><n-form-item :label="t('common.sortOrder')"
        ><n-input-number
          :value="categoryForm.sort_order"
          :min="-2147483648"
          :max="2147483647"
          :precision="0"
          @update:value="
            (v: number | null) => (categoryForm.sort_order = v ?? 0)
          " /></n-form-item></n-form
    ><template #footer
      ><n-space justify="end"
        ><n-button :disabled="categorySaving" @click="categoryShow = false">{{
          t('common.cancel')
        }}</n-button
        ><n-button type="primary" :loading="categorySaving" @click="saveCategory">{{
          t('dictionary.saveCategory')
        }}</n-button></n-space
      ></template
    >
  </n-modal>
</template>
<style scoped src="./DictionaryView.css"></style>
