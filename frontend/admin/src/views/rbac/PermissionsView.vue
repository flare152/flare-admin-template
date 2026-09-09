<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="search" @reset="resetSearch">
      <template #search>
        <ListPageSearchField :label="t('permission.name')">
          <n-input
            v-model:value="nameKeyword"
            clearable
            :placeholder="t('permission.namePlaceholder')"
            @keyup.enter="search"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('permission.code')">
          <n-input
            v-model:value="codeKeyword"
            clearable
            :placeholder="t('permission.codePlaceholder')"
            @keyup.enter="search"
          />
        </ListPageSearchField>
      </template>

      <template #search-extra>
        <ListPageSearchField :label="t('permission.permissionType')">
          <n-select
            v-model:value="typeFilter"
            :options="typeOptions"
            clearable
            :placeholder="t('permission.all')"
          />
        </ListPageSearchField>
      </template>

      <template #actions>
        <n-button
          v-if="auth.hasButton('admin:rbac:permissions:create')"
          type="primary"
          size="small"
          @click="openCreate"
          >{{ t('permission.create') }}</n-button
        >
      </template>

      <template #table>
        <n-text depth="3" class="table-hint">{{ t('permission.treeHelp') }}</n-text>
        <n-data-table
          flex-height
          :columns="columns"
          :data="rows"
          :row-key="rowKey"
          :children-key="'children'"
          default-expand-all
          striped
        />
      </template>

      <template #pagination>
        <n-pagination
          v-model:page="page"
          :page-size="pageSize"
          :item-count="total"
          @update:page="onPageChange"
        />
      </template>
    </ListPage>
  </section>

  <n-modal
    v-model:show="showModal"
    preset="card"
    :title="editingCode ? t('permission.edit') : t('permission.create')"
    style="width: min(920px, 95vw)"
  >
    <n-form label-placement="left" :label-width="96">
      <n-grid :cols="2" :x-gap="16">
        <n-form-item-gi :label="t('permission.name')">
          <n-input v-model:value="form.name" :placeholder="t('permission.namePlaceholder')" />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.code')">
          <n-input
            v-model:value="form.code"
            :placeholder="t('permission.codeExample')"
            :disabled="!!editingCode"
          />
        </n-form-item-gi>
        <n-form-item-gi :label="t('common.type')">
          <n-select v-model:value="form.resource_type" :options="typeOptions" />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.parent')">
          <n-tree-select
            v-model:value="parentCodeForSelect"
            :options="parentSelectOptions"
            :placeholder="t('permission.parentPlaceholder')"
            clearable
            filterable
            show-line
            default-expand-all
            :consistent-menu-width="false"
            style="width: 100%"
          />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.routeName')">
          <n-input
            v-model:value="form.route_name"
            :placeholder="t('permission.routeNamePlaceholder')"
          />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.routePath')">
          <n-input
            v-model:value="form.route_path"
            :placeholder="t('permission.routePathPlaceholder')"
          />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.componentPath')">
          <n-input
            v-model:value="form.component_path"
            :placeholder="t('permission.componentPathPlaceholder')"
          />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.icon')">
          <IonIconPickerField v-model="form.icon" />
        </n-form-item-gi>
        <n-form-item-gi :label="t('common.sortOrder')">
          <n-input-number v-model:value="form.sort_order" :min="0" />
        </n-form-item-gi>
        <n-form-item-gi :label="t('permission.visible')">
          <n-switch v-model:value="form.visible" />
        </n-form-item-gi>
      </n-grid>
      <n-form-item :label="t('permission.description')">
        <n-input
          v-model:value="form.description"
          type="textarea"
          :autosize="{ minRows: 2, maxRows: 4 }"
        />
      </n-form-item>

      <n-divider>{{ t('permission.resources') }}</n-divider>
      <n-space vertical :size="8">
        <div v-for="(r, idx) in form.api_resources" :key="idx" class="api-resource-row">
          <n-select
            v-model:value="r.method"
            :options="methodOptions"
            style="width: 130px; flex-shrink: 0"
          />
          <div class="api-resource-row-path">
            <n-input v-model:value="r.path_pattern" placeholder="/api/v1/admin/xxx" />
          </div>
          <n-input-number
            v-model:value="r.priority"
            :min="0"
            style="width: 120px; flex-shrink: 0"
          />
          <n-button
            quaternary
            type="error"
            class="api-resource-row-del"
            @click="removeResource(idx)"
          >
            {{ t('common.delete') }}
          </n-button>
        </div>
        <n-button dashed @click="addResource">{{ t('permission.addResource') }}</n-button>
      </n-space>
    </n-form>

    <template #footer>
      <n-space justify="end">
        <n-button @click="showModal = false">{{ t('common.cancel') }}</n-button>
        <n-button type="primary" @click="submitModal">{{ t('common.confirm') }}</n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<script setup lang="ts">
import { notifyError } from '@/api/errors';
import { t, permissionLabel } from '@/i18n';

import { useAuthStore } from '@/stores/auth';
const auth = useAuthStore();
import { computed, h, onMounted, ref, withDirectives } from 'vue';
import { ListPage, ListPageSearchField } from '@/components/ListPage';
import {
  NButton,
  NDataTable,
  NDivider,
  NForm,
  NFormItem,
  NFormItemGi,
  NGrid,
  NInput,
  NInputNumber,
  NModal,
  NPagination,
  NSelect,
  NSpace,
  NSwitch,
  NText,
  NTreeSelect,
  useMessage,
  useDialog,
  type DataTableColumns,
  type TreeSelectOption,
} from 'naive-ui';
import {
  deletePermission,
  listPermissionsPage,
  listPermissionsParentSelectTree,
  upsertPermission,
  type PermissionDetail,
} from '@/modules/iam/api';
import { permBtnDirective } from '@/directives/perm-btn';
import IonIconPickerField from './IonIconPickerField.vue';

const message = useMessage();
const dialog = useDialog();
const loading = ref(false);
const rows = ref<PermissionDetail[]>([]);
const nameKeyword = ref('');
const codeKeyword = ref('');
const typeFilter = ref<string | null>(null);
const page = ref(1);
const pageSize = ref(10);
const total = ref(0);
const showModal = ref(false);
const editingCode = ref('');
const parentSelectOptions = ref<TreeSelectOption[]>([]);

const parentCodeForSelect = computed<string | null>({
  get() {
    const v = form.value.parent_code.trim();
    return v.length ? v : null;
  },
  set(v) {
    form.value.parent_code = typeof v === 'string' && v.trim().length ? v.trim() : '';
  },
});

const typeOptions = computed(() => [
  { label: t('permission.menu'), value: 'menu' },
  { label: t('permission.menuGroup'), value: 'menu_group' },
  { label: t('permission.button'), value: 'button' },
  { label: t('permission.api'), value: 'api' },
]);
const methodOptions = [
  { label: 'GET', value: 'GET' },
  { label: 'POST', value: 'POST' },
  { label: 'PUT', value: 'PUT' },
  { label: 'DELETE', value: 'DELETE' },
  { label: '*', value: '*' },
];

const form = ref({
  code: '',
  name: '',
  description: '',
  resource_type: 'api',
  parent_code: '',
  route_name: '',
  route_path: '',
  component_path: '',
  icon: '',
  sort_order: 0,
  visible: true,
  api_resources: [] as Array<{ method: string; path_pattern: string; priority: number }>,
});

const rowKey = (row: PermissionDetail) => row.code;

function onPageChange(p: number) {
  page.value = p;
  void reload();
}

async function reload() {
  loading.value = true;
  try {
    const out = await listPermissionsPage({
      page: page.value,
      page_size: pageSize.value,
      name: nameKeyword.value.trim() || undefined,
      code: codeKeyword.value.trim() || undefined,
      resource_type: typeFilter.value || undefined,
    });
    rows.value = Array.isArray(out.items) ? out.items : [];
    total.value = out.total;
    page.value = out.page;
    pageSize.value = out.page_size;
  } catch (e: unknown) {
    notifyError(e, message.error);
  } finally {
    loading.value = false;
  }
}

function resetSearch() {
  nameKeyword.value = '';
  codeKeyword.value = '';
  typeFilter.value = null;
  page.value = 1;
  void reload();
}

function search() {
  page.value = 1;
  void reload();
}

function resetForm() {
  form.value = {
    code: '',
    name: '',
    description: '',
    resource_type: 'api',
    parent_code: '',
    route_name: '',
    route_path: '',
    component_path: '',
    icon: '',
    sort_order: 0,
    visible: true,
    api_resources: [],
  };
}

async function loadParentSelectOptions() {
  try {
    const nodes = await listPermissionsParentSelectTree(editingCode.value || undefined);
    parentSelectOptions.value = nodes as TreeSelectOption[];
  } catch (e: unknown) {
    notifyError(e, message.error);
    parentSelectOptions.value = [];
  }
}

function openCreate() {
  editingCode.value = '';
  resetForm();
  showModal.value = true;
  void loadParentSelectOptions();
}

function openEdit(row: PermissionDetail) {
  editingCode.value = row.code;
  form.value = {
    code: row.code,
    name: row.name,
    description: row.description || '',
    resource_type: row.resource_type || 'api',
    parent_code: row.parent_code || '',
    route_name: row.route_name || '',
    route_path: row.route_path || '',
    component_path: row.component_path || '',
    icon: row.icon || '',
    sort_order: row.sort_order || 0,
    visible: row.visible ?? true,
    api_resources: (row.api_resources || []).map((x) => ({
      method: x.method,
      path_pattern: x.path_pattern,
      priority: x.priority,
    })),
  };
  showModal.value = true;
  void loadParentSelectOptions();
}

function addResource() {
  form.value.api_resources.push({ method: 'GET', path_pattern: '', priority: 700 });
}

function removeResource(idx: number) {
  form.value.api_resources.splice(idx, 1);
}

async function submitModal() {
  const payload = {
    code: form.value.code.trim(),
    name: form.value.name.trim(),
    description: form.value.description.trim() || undefined,
    resource_type: form.value.resource_type,
    parent_code: form.value.parent_code.trim() || undefined,
    route_name: form.value.route_name.trim() || undefined,
    route_path: form.value.route_path.trim() || undefined,
    component_path: form.value.component_path.trim() || undefined,
    icon: form.value.icon.trim() || undefined,
    sort_order: form.value.sort_order,
    visible: form.value.visible,
    api_resources: form.value.api_resources
      .map((x) => ({
        method: x.method.trim(),
        path_pattern: x.path_pattern.trim(),
        priority: x.priority || 0,
      }))
      .filter((x) => x.method && x.path_pattern),
  };
  if (!payload.code || !payload.name) {
    message.warning(t('permission.required'));
    return;
  }
  try {
    await upsertPermission(payload);
    message.success(t('permission.saved'));
    showModal.value = false;
    await reload();
  } catch (e: unknown) {
    notifyError(e, message.error);
  }
}

function doDelete(row: PermissionDetail) {
  dialog.warning({
    title: t('permission.deleteTitle'),
    content: t('permission.deleteConfirmation', { name: row.name }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: () => performDelete(row),
  });
}
async function performDelete(row: PermissionDetail) {
  try {
    await deletePermission(row.code);
    message.success(t('permission.deleted'));
    await reload();
  } catch (e: unknown) {
    notifyError(e, message.error);
  }
}

function permLink(text: string, perm: string, props: Record<string, unknown>) {
  return withDirectives(h('a', props, text), [[permBtnDirective, perm]]);
}

const columns = computed<DataTableColumns<PermissionDetail>>(() => [
  {
    title: t('permission.name'),
    key: 'name',
    render: (row) => permissionLabel(row.code, row.name),
  },
  { title: t('permission.code'), key: 'code' },
  { title: t('common.type'), key: 'resource_type' },
  { title: t('permission.path'), key: 'route_path', render: (r) => r.route_path || '—' },
  { title: t('common.sortOrder'), key: 'sort_order', render: (r) => String(r.sort_order ?? 0) },
  {
    title: t('common.status'),
    key: 'visible',
    render: (r) => (r.visible === false ? t('permission.disabled') : t('common.enabled')),
  },
  {
    title: t('common.actions'),
    key: 'actions',
    render: (r) =>
      h('div', { style: 'display:flex;gap:8px;flex-wrap:wrap;' }, [
        permLink(t('common.edit'), 'admin:rbac:permissions:update', {
          style: 'cursor:pointer;color:#2080f0;',
          onClick: () => openEdit(r),
        }),
        permLink(t('common.delete'), 'admin:rbac:permissions:delete', {
          style: 'cursor:pointer;color:#d03050;',
          onClick: () => {
            void doDelete(r);
          },
        }),
      ]),
  },
]);

onMounted(() => {
  void reload();
});
</script>

<style scoped>
.table-hint {
  display: block;
  margin-bottom: 8px;
}

.api-resource-row {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-width: 0;
}

.api-resource-row-path {
  flex: 1;
  min-width: 140px;
}

.api-resource-row-del {
  flex-shrink: 0;
}
</style>
