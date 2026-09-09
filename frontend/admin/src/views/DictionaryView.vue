<script setup lang="ts">
import { ref, h, onMounted } from 'vue';
import { NButton, NSpace, NTag, useMessage, useDialog, type DataTableColumns } from 'naive-ui';
import {
  systemGet,
  systemSave,
  systemDelete,
  dateTime,
  type Dictionary,
  type Page,
} from '@/api/system';
import { useAuthStore } from '@/stores/auth';
const auth = useAuthStore(),
  message = useMessage(),
  dialog = useDialog();
const data = ref<Dictionary[]>([]),
  total = ref(0),
  page = ref(1),
  keyword = ref(''),
  loading = ref(false),
  saving = ref(false),
  error = ref(''),
  show = ref(false),
  editing = ref('');
const blank = () => ({
  code: '',
  name: '',
  description: '',
  is_active: true,
  items: [] as Dictionary['items'],
});
const form = ref(blank());
async function load() {
  loading.value = true;
  error.value = '';
  try {
    const p = await systemGet<Page<Dictionary>>('/dictionaries', {
      page: page.value,
      keyword: keyword.value,
    });
    data.value = p.items;
    total.value = p.total;
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}
async function edit(row?: Dictionary) {
  editing.value = row?.id || '';
  try {
    form.value = row ? await systemGet<Dictionary>('/dictionaries/' + row.id) : blank();
    show.value = true;
  } catch (e) {
    message.error(String(e));
  }
}
async function save() {
  saving.value = true;
  try {
    await systemSave('/dictionaries', form.value, editing.value);
    show.value = false;
    message.success('字典已保存');
    await load();
  } catch (e) {
    message.error(String(e));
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
        await load();
      } catch (e) {
        message.error(String(e));
        return false;
      }
    },
  });
}
const cols: DataTableColumns<Dictionary> = [
  { title: '字典名称', key: 'name', minWidth: 140 },
  {
    title: '编码',
    key: 'code',
    minWidth: 150,
    render: (r) => h('span', { class: 'mono' }, r.code),
  },
  { title: '字典项', key: 'item_count', width: 90 },
  {
    title: '状态',
    key: 'is_active',
    width: 90,
    render: (r) =>
      h(NTag, { type: r.is_active ? 'success' : 'default', bordered: false, size: 'small' }, () =>
        r.is_active ? '启用' : '停用',
      ),
  },
  { title: '更新时间', key: 'updated_at', minWidth: 180, render: (r) => dateTime(r.updated_at) },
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
  <section class="page">
    <header class="page-heading">
      <div>
        <h1>数据字典</h1>
        <p>统一管理当前工作空间的枚举、选项和业务分类。</p>
      </div>
      <n-button v-if="auth.hasButton('admin:dictionaries:create')" type="primary" @click="edit()"
        >＋ 新建字典</n-button
      >
    </header>
    <n-alert v-if="error" type="error" style="margin-bottom: 16px">{{ error }}</n-alert>
    <div class="panel">
      <div class="toolbar">
        <n-input
          v-model:value="keyword"
          clearable
          placeholder="搜索名称或编码"
          style="max-width: 320px"
          @keyup.enter="
            page = 1;
            load();
          "
        /><n-space
          ><n-button
            @click="
              page = 1;
              load();
            "
            >查询</n-button
          ><n-button
            @click="
              keyword = '';
              page = 1;
              load();
            "
            >重置</n-button
          ></n-space
        >
      </div>
      <div class="table-pad">
        <n-data-table
          :columns="cols"
          :data="data"
          :loading="loading"
          :bordered="false"
          :scroll-x="800"
        />
      </div>
      <div class="pagination">
        <n-pagination v-model:page="page" :item-count="total" :page-size="20" @update:page="load" />
      </div>
    </div>
  </section>
  <n-drawer v-model:show="show" width="min(700px, 100vw)"
    ><n-drawer-content :title="editing ? '字典详情' : '新建字典'" closable
      ><n-form label-placement="top"
        ><n-grid :cols="2" :x-gap="18"
          ><n-form-item-gi label="字典名称"
            ><n-input v-model:value="form.name" maxlength="128" /></n-form-item-gi
          ><n-form-item-gi label="字典编码"
            ><n-input
              v-model:value="form.code"
              placeholder="例如 order_status"
              maxlength="64" /></n-form-item-gi></n-grid
        ><n-form-item label="说明"
          ><n-input
            v-model:value="form.description"
            type="textarea"
            maxlength="1000" /></n-form-item
        ><n-form-item label="状态"><n-switch v-model:value="form.is_active" /></n-form-item
        ><n-divider>字典项</n-divider>
        <div
          v-for="(item, index) in form.items"
          :key="index"
          style="
            display: grid;
            grid-template-columns: 1fr 1fr 70px 40px 44px;
            gap: 8px;
            margin-bottom: 12px;
          "
        >
          <n-input v-model:value="item.label" placeholder="标签" aria-label="字典标签" /><n-input
            v-model:value="item.value"
            placeholder="值"
            aria-label="字典值"
          /><n-input-number
            v-model:value="item.sort_order"
            :show-button="false"
            aria-label="排序"
          /><n-switch v-model:value="item.is_active" aria-label="启用" /><n-button
            quaternary
            @click="form.items.splice(index, 1)"
            aria-label="移除字典项"
            >×</n-button
          >
        </div>
        <n-button
          dashed
          block
          @click="
            form.items.push({
              label: '',
              value: '',
              sort_order: form.items.length,
              is_active: true,
            })
          "
          >＋ 添加字典项</n-button
        ></n-form
      ><template #footer
        ><n-space
          ><n-button @click="show = false">取消</n-button
          ><n-button
            v-if="
              auth.hasButton(editing ? 'admin:dictionaries:update' : 'admin:dictionaries:create')
            "
            type="primary"
            :loading="saving"
            @click="save"
            >保存字典</n-button
          ></n-space
        ></template
      ></n-drawer-content
    ></n-drawer
  >
</template>
