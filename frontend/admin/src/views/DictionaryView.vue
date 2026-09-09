<script setup lang="ts">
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
import {
  BookOutline,
  FolderOpenOutline,
  AddOutline,
  SearchOutline,
  RefreshOutline,
} from '@vicons/ionicons5';
import {
  systemGet,
  systemSave,
  systemDelete,
  dateTime,
  type Dictionary,
  type DictionaryCategory,
  type Page,
} from '@/api/system';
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
  category_id: null as string | null,
  description: '',
  is_active: true,
  items: [] as Dictionary['items'],
});
const form = ref(blank());
const canEdit = computed(() =>
  auth.hasButton(editing.value ? 'admin:dictionaries:update' : 'admin:dictionaries:create'),
);
const categoryOptions = computed(() =>
  categories.value.map((c) => ({ label: c.name, value: c.id })),
);
const filterOptions = computed(() => [
  { label: '全部字典', value: 'all' },
  { label: '未分类', value: 'uncategorized' },
  ...categoryOptions.value,
]);
const currentCategory = computed(
  () => filterOptions.value.find((c) => c.value === category.value)?.label || '全部字典',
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
    if (current === request) error.value = e instanceof Error ? e.message : '请求失败，请重试';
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
function selectPreview(row: Dictionary) {
  preview.value = row;
  previewValue.value = null;
  previewVersion.value++;
}
async function edit(row?: Dictionary) {
  editing.value = row?.id || '';
  try {
    form.value = row
      ? await systemGet<Dictionary>('/dictionaries/' + row.id)
      : {
          ...blank(),
          category_id: categoryOptions.value.some((c) => c.value === category.value)
            ? category.value
            : null,
        };
    show.value = true;
  } catch (e) {
    message.error(e instanceof Error ? e.message : '请求失败，请重试');
  }
}
async function save() {
  saving.value = true;
  try {
    const saved = await systemSave<Dictionary>('/dictionaries', form.value, editing.value);
    show.value = false;
    message.success('字典已保存');
    if (preview.value?.id === saved.id) selectPreview(saved);
    await load();
  } catch (e) {
    message.error(e instanceof Error ? e.message : '请求失败，请重试');
  } finally {
    saving.value = false;
  }
}
function remove(row: Dictionary) {
  dialog.warning({
    title: '删除字典',
    content: '删除“' + row.name + '”及其全部字典项？',
    positiveText: '删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await systemDelete('/dictionaries', row.id);
        if (preview.value?.id === row.id) preview.value = null;
        await load();
      } catch (e) {
        message.error(e instanceof Error ? e.message : '请求失败，请重试');
        return false;
      }
    },
  });
}
const categoryShow = ref(false),
  categoryEditing = ref(''),
  categorySaving = ref(false);
const categoryForm = ref({ code: '', name: '', sort_order: 0 });
function editCategory(row?: DictionaryCategory) {
  categoryEditing.value = row?.id || '';
  categoryForm.value = {
    code: row?.code || '',
    name: row?.name || '',
    sort_order: row?.sort_order || 0,
  };
  categoryShow.value = true;
}
async function saveCategory() {
  categorySaving.value = true;
  try {
    await systemSave('/dictionary-categories', categoryForm.value, categoryEditing.value);
    categoryShow.value = false;
    message.success('分类已保存');
    await load();
  } catch (e) {
    message.error(e instanceof Error ? e.message : '请求失败，请重试');
  } finally {
    categorySaving.value = false;
  }
}
function deleteCategory(row: DictionaryCategory) {
  dialog.warning({
    title: '删除分类',
    content: '删除“' + row.name + '”？有字典的分类需先将字典移到其他分类。',
    positiveText: '删除',
    negativeText: '取消',
    onPositiveClick: async () => {
      try {
        await systemDelete('/dictionary-categories', row.id);
        if (category.value === row.id) category.value = 'all';
        await load();
      } catch (e) {
        message.error(e instanceof Error ? e.message : '请求失败，请重试');
        return false;
      }
    },
  });
}
const selectedGroup = computed(() => categories.value.find((c) => c.id === category.value));
const cols: DataTableColumns<Dictionary> = [
  {
    title: '字典',
    key: 'name',
    minWidth: 220,
    render: (r) =>
      h('div', { class: 'dictionary-name' }, [
        h('span', { class: 'dictionary-symbol' }, h(NIcon, { component: BookOutline })),
        h('div', {}, [
          h(NButton, { text: true, onClick: () => selectPreview(r) }, () => r.name),
          h('div', { class: 'mono dictionary-code' }, r.code),
        ]),
      ]),
  },
  {
    title: '分类',
    key: 'category_id',
    minWidth: 110,
    render: (r) => categories.value.find((c) => c.id === r.category_id)?.name || '未分类',
  },
  { title: '选项', key: 'item_count', width: 70 },
  {
    title: '状态',
    key: 'is_active',
    width: 80,
    render: (r) =>
      h(
        NTag,
        { type: r.is_active ? 'success' : 'default', bordered: false, size: 'small', round: true },
        () => (r.is_active ? '启用' : '停用'),
      ),
  },
  { title: '更新时间', key: 'updated_at', minWidth: 172, render: (r) => dateTime(r.updated_at) },
  {
    title: '操作',
    key: 'actions',
    width: 140,
    render: (r) =>
      h(NSpace, {}, () => [
        h(NButton, { text: true, type: 'primary', onClick: () => edit(r) }, () =>
          auth.hasButton('admin:dictionaries:update') ? '编辑' : '查看',
        ),
        auth.hasButton('admin:dictionaries:delete')
          ? h(NButton, { text: true, type: 'error', onClick: () => remove(r) }, () => '删除')
          : null,
      ]),
  },
];
onMounted(load);
</script>
<template>
  <section class="page dictionary-page">
    <header class="page-heading">
      <div>
        <div class="page-kicker">系统管理 / 基础数据</div>
        <h1>数据字典</h1>
        <p>集中维护业务选项，让每个表单使用一致的数据。</p>
      </div>
      <n-button v-if="auth.hasButton('admin:dictionaries:create')" type="primary" @click="edit()"
        ><template #icon><n-icon :component="AddOutline" /></template>新建字典</n-button
      >
    </header>
    <n-alert v-if="error" type="error" style="margin-bottom: 16px"
      >{{ error }} <n-button text @click="load">重新加载</n-button></n-alert
    >
    <div class="dictionary-workspace">
      <aside class="panel category-panel">
        <div class="category-heading">
          <span><n-icon :component="FolderOpenOutline" /> 字典分类</span
          ><n-button
            v-if="auth.hasButton('admin:dictionaries:create')"
            quaternary
            circle
            size="small"
            aria-label="新建分类"
            @click="editCategory()"
            ><n-icon :component="AddOutline"
          /></n-button>
        </div>
        <div class="category-mobile">
          <n-select
            :value="category"
            :options="filterOptions"
            aria-label="筛选分类"
            @update:value="filter"
          />
        </div>
        <nav class="category-list" aria-label="字典分类">
          <button :class="{ active: category === 'all' }" @click="filter('all')">
            <span>全部字典</span><n-icon :component="BookOutline" />
          </button>
          <button
            :class="{ active: category === 'uncategorized' }"
            @click="filter('uncategorized')"
          >
            <span>未分类</span><span>—</span>
          </button>
          <div class="category-divider">
            自定义分类 <span>{{ categories.length }}</span>
          </div>
          <button
            v-for="c in categories"
            :key="c.id"
            :class="{ active: category === c.id }"
            @click="filter(c.id)"
          >
            <span>{{ c.name }}</span
            ><span class="category-count">{{ c.dictionary_count }}</span>
          </button>
          <p v-if="!categories.length" class="category-hint">
            {{
              auth.hasButton('admin:dictionaries:create')
                ? '点击右上角 ＋ 创建分类，按业务组织字典。'
                : '暂无自定义分类。'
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
              >编辑分类</n-button
            ><n-button
              v-if="auth.hasButton('admin:dictionaries:delete')"
              text
              size="tiny"
              type="error"
              @click="deleteCategory(selectedGroup)"
              >删除分类</n-button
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
          <template #search-hint
            ><div class="dictionary-table-heading">
              <div>
                <strong>{{ currentCategory }}</strong
                ><span>{{ total }} 个字典</span>
              </div>
              <n-button quaternary circle aria-label="刷新字典" :loading="loading" @click="load"
                ><n-icon :component="RefreshOutline"
              /></n-button></div
          ></template>
          <template #search
            ><n-input
              v-model:value="keyword"
              clearable
              placeholder="搜索字典名称或编码"
              aria-label="搜索字典"
              @keyup.enter="search"
              ><template #prefix><n-icon :component="SearchOutline" /></template></n-input
          ></template>
          <template #table
            ><div class="table-pad">
              <n-data-table
                :columns="cols"
                :data="data"
                :bordered="false"
                :scroll-x="792"
                :row-key="(row: Dictionary) => row.id"
                ><template #empty
                  ><n-empty description="暂无匹配字典"
                    ><template #extra>调整搜索条件，或新建第一个字典。</template></n-empty
                  ></template
                ></n-data-table
              >
            </div></template
          >
          <template #pagination
            ><n-pagination
              v-model:page="page"
              :item-count="total"
              :page-size="20"
              :page-slot="5"
              @update:page="load"
          /></template>
        </ListPage>
        <div class="panel dictionary-preview">
          <div class="preview-copy">
            <span class="preview-mark"><n-icon :component="BookOutline" /></span>
            <div>
              <h2>{{ preview ? preview.name + ' · 选择预览' : '字典选项，即用即选' }}</h2>
              <p>
                {{
                  preview
                    ? '预览当前启用的选项，选择不会修改字典数据。'
                    : '点击列表中的字典名称，查看业务表单中的实际选择效果。'
                }}
              </p>
            </div>
          </div>
          <div v-if="preview" class="preview-control">
            <DictionarySelect
              v-if="preview.is_active"
              :key="previewVersion"
              v-model:value="previewValue"
              :dictionary-code="preview.code"
              :aria-label="preview.name + '选择预览'"
            /><n-tag v-else>字典已停用，业务选择器不可用</n-tag
            ><small v-if="previewValue"
              >已选值：<code>{{ previewValue }}</code></small
            >
          </div>
          <span v-else class="preview-caption">启用选项 · 自动排序 · 支持搜索</span>
        </div>
      </div>
    </div>
  </section>
  <n-drawer v-model:show="show" width="min(760px, 100vw)" :mask-closable="!saving">
    <n-drawer-content :title="editing ? '字典详情' : '新建字典'" closable>
      <n-form label-placement="top" :disabled="!canEdit || saving">
        <n-grid cols="1 540:2" :x-gap="18"
          ><n-form-item-gi label="字典名称" required
            ><n-input
              v-model:value="form.name"
              maxlength="128"
              placeholder="例如 订单状态" /></n-form-item-gi
          ><n-form-item-gi label="字典编码" required
            ><n-input
              v-model:value="form.code"
              placeholder="例如 order_status"
              maxlength="64" /></n-form-item-gi
        ></n-grid>
        <n-form-item label="所属分类"
          ><n-select
            v-model:value="form.category_id"
            :options="categoryOptions"
            clearable
            filterable
            placeholder="未分类"
        /></n-form-item>
        <n-form-item label="说明"
          ><n-input
            v-model:value="form.description"
            type="textarea"
            maxlength="1000"
            :autosize="{ minRows: 2, maxRows: 4 }"
            placeholder="说明字典的用途与选项约定"
        /></n-form-item>
        <n-form-item label="启用字典"><n-switch v-model:value="form.is_active" /></n-form-item>
        <n-divider>字典项 · {{ form.items.length }} / 200</n-divider>
        <p class="item-help">
          标签用于展示，值用于存储。排序数字越小越靠前，停用项不会出现在业务选择器中。
        </p>
        <div class="dictionary-item-scroll">
          <div class="dictionary-item-head">
            <span>展示标签</span><span>存储值</span><span>排序</span><span>启用</span><span></span>
          </div>
          <div v-for="(item, index) in form.items" :key="index" class="dictionary-item-row">
            <n-input
              v-model:value="item.label"
              placeholder="如 待处理"
              maxlength="128"
              aria-label="字典标签"
            /><n-input
              v-model:value="item.value"
              placeholder="如 pending"
              maxlength="128"
              aria-label="字典值"
            /><n-input-number
              :value="item.sort_order"
              :min="-2147483648"
              :max="2147483647"
              :precision="0"
              :show-button="false"
              aria-label="排序"
              @update:value="(v: number | null) => (item.sort_order = v ?? 0)"
            /><n-switch v-model:value="item.is_active" aria-label="启用" /><n-button
              quaternary
              :disabled="!canEdit || saving"
              aria-label="移除字典项"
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
              value: '',
              sort_order: form.items.length,
              is_active: true,
            })
          "
          >＋ 添加字典项</n-button
        >
      </n-form>
      <template #footer
        ><n-space
          ><n-button :disabled="saving" @click="show = false">取消</n-button
          ><n-button v-if="canEdit" type="primary" :loading="saving" @click="save"
            >保存字典</n-button
          ></n-space
        ></template
      >
    </n-drawer-content>
  </n-drawer>
  <n-modal
    v-model:show="categoryShow"
    preset="card"
    :title="categoryEditing ? '编辑分类' : '新建分类'"
    style="width: min(460px, 94vw)"
    :mask-closable="!categorySaving"
  >
    <n-form label-placement="top" :disabled="categorySaving"
      ><n-form-item label="分类名称" required
        ><n-input
          v-model:value="categoryForm.name"
          maxlength="128"
          placeholder="例如 订单与交易" /></n-form-item
      ><n-form-item label="分类编码" required
        ><n-input
          v-model:value="categoryForm.code"
          maxlength="64"
          placeholder="例如 order" /></n-form-item
      ><n-form-item label="排序"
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
        ><n-button :disabled="categorySaving" @click="categoryShow = false">取消</n-button
        ><n-button type="primary" :loading="categorySaving" @click="saveCategory"
          >保存分类</n-button
        ></n-space
      ></template
    >
  </n-modal>
</template>
<style scoped>
.page-kicker {
  color: var(--console-muted);
  font-size: 11px;
  letter-spacing: 1px;
  margin-bottom: 12px;
}
.dictionary-workspace {
  display: grid;
  grid-template-columns: 224px minmax(0, 1fr);
  gap: 20px;
  align-items: start;
}
.category-panel {
  padding: 14px 12px;
  min-height: 340px;
}
.category-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 6px 16px;
  font-weight: 600;
  color: var(--console-ink);
}
.category-heading > span {
  display: flex;
  gap: 8px;
  align-items: center;
}
.category-list button {
  font: inherit;
  font-size: 13px;
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  background: transparent;
  border: 0;
  border-left: 3px solid transparent;
  border-radius: 6px;
  padding: 11px 12px;
  margin-bottom: 4px;
  color: var(--console-muted);
  cursor: pointer;
  text-align: left;
}
.category-list button > span:first-child {
  overflow-wrap: anywhere;
}
.category-list button:hover {
  background: var(--console-soft);
}
.category-list button.active {
  background: color-mix(in srgb, var(--console-blue) 9%, transparent);
  color: var(--console-blue);
  border-left-color: var(--console-blue);
  font-weight: 600;
}
.category-count {
  font-family: 'SFMono-Regular', Consolas, monospace;
  font-size: 11px;
  border-radius: 5px;
  padding: 1px 6px;
  background: var(--console-soft);
}
.category-divider {
  padding: 18px 12px 10px;
  font-size: 11px;
  color: var(--console-muted);
  display: flex;
  justify-content: space-between;
  border-top: 1px solid var(--console-line);
  margin-top: 12px;
}
.category-hint {
  padding: 0 12px;
  color: var(--console-muted);
  font-size: 12px;
  line-height: 1.8;
}
.category-actions {
  border-top: 1px solid var(--console-line);
  margin-top: 22px;
  padding: 14px 12px 0;
}
.category-actions > span {
  display: block;
  overflow-wrap: anywhere;
  color: var(--console-muted);
  margin-bottom: 12px;
}
.category-mobile {
  display: none;
}
.dictionary-main {
  min-width: 0;
  display: grid;
  gap: 18px;
}
.dictionary-table-heading {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 18px 22px 0;
}
.dictionary-table-heading strong {
  color: var(--console-ink);
  font-size: 16px;
}
.dictionary-table-heading span {
  margin-left: 12px;
  color: var(--console-muted);
  font-size: 12px;
}
.dictionary-table .toolbar {
  border: none;
  padding: 18px 22px;
}
.dictionary-table .table-pad {
  padding: 0 22px 16px;
  min-height: 250px;
}
.dictionary-preview {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 20px;
  padding: 24px;
}
.preview-copy {
  display: flex;
  align-items: center;
  gap: 14px;
}
.preview-mark {
  display: grid;
  place-items: center;
  color: var(--console-blue);
  background: var(--console-soft);
  width: 40px;
  height: 44px;
  border-radius: 10px 10px 10px 3px;
  flex-shrink: 0;
  font-size: 21px;
}
.preview-copy h2 {
  font-size: 14px;
  color: var(--console-ink);
  margin: 0 0 6px;
  font-weight: 600;
}
.preview-copy p,
.preview-caption {
  color: var(--console-muted);
  font-size: 12px;
  margin: 0;
  line-height: 1.8;
}
.preview-control {
  width: 280px;
  max-width: 100%;
}
.preview-control small {
  display: block;
  margin-top: 8px;
  color: var(--console-muted);
}
:deep(.dictionary-name) {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 4px 0;
}
:deep(.dictionary-symbol) {
  display: grid;
  place-items: center;
  width: 32px;
  height: 36px;
  background: var(--console-soft);
  color: var(--console-blue);
  border-radius: 7px;
  flex-shrink: 0;
}
:deep(.dictionary-code) {
  color: var(--console-muted);
  margin-top: 4px;
  font-size: 11px;
}
.item-help {
  font-size: 12px;
  color: #748298;
  line-height: 1.8;
}
.dictionary-item-scroll {
  overflow-x: auto;
}
.dictionary-item-head,
.dictionary-item-row {
  display: grid;
  grid-template-columns: 1fr 1fr 72px 40px 32px;
  gap: 10px;
  align-items: center;
  min-width: 490px;
  margin-bottom: 12px;
}
.dictionary-item-head {
  color: #748298;
  font-size: 12px;
}
@media (max-width: 1100px) {
  .dictionary-workspace {
    grid-template-columns: 190px minmax(0, 1fr);
    gap: 16px;
  }
}
@media (max-width: 800px) {
  .dictionary-workspace {
    grid-template-columns: minmax(0, 1fr);
  }
  .category-panel {
    min-height: 0;
    padding: 12px 16px;
  }
  .category-heading {
    padding: 0 0 8px;
  }
  .category-mobile {
    display: block;
  }
  .category-list {
    display: none;
  }
  .category-actions {
    margin-top: 12px;
    padding: 12px 0 0;
  }
  .dictionary-table .table-pad {
    padding: 0 12px 12px;
    min-height: 190px;
  }
  .dictionary-table-heading {
    padding: 14px 14px 0;
  }
  .dictionary-table .toolbar {
    padding: 14px;
  }
  .dictionary-preview {
    padding: 18px;
  }
  .preview-caption {
    display: none;
  }
}

.dictionary-table {
  padding: 0;
  height: auto;
}
.dictionary-table :deep(.list-page__toolbar) {
  padding: 16px 22px 18px;
  gap: 16px;
  background: transparent;
}
.dictionary-table :deep(.list-page__search-grid) {
  display: block;
  max-width: 360px;
  width: 100%;
}
.dictionary-table :deep(.list-page__search-main) {
  justify-content: space-between;
}
.dictionary-table :deep(.list-page__search-actions) {
  padding-top: 0;
}
.dictionary-table :deep(.list-page__table-body) {
  padding: 0;
}
.dictionary-table :deep(.list-page__pagination) {
  padding: 16px 20px;
}
.dictionary-table-heading {
  padding: 0;
}
@media (max-width: 800px) {
  .dictionary-table :deep(.list-page__toolbar) {
    padding: 14px;
  }
  .dictionary-table :deep(.list-page__search-actions) {
    justify-content: flex-start;
  }
  .dictionary-table-heading {
    padding: 0;
  }
}
</style>
