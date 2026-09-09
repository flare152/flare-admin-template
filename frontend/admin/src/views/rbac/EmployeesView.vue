<template>
  <section class="page table-page">
    <ListPage :loading="loading" @search="searchEmployees" @reset="resetSearch">
      <template #search>
        <ListPageSearchField v-if="!auth.tenantId" :label="t('目标租户')"
          ><n-select
            v-model:value="selectedTenant"
            :options="tenantOptions"
            :placeholder="t('请选择租户')"
            @update:value="
              page = 1;
              reload();
            "
        /></ListPageSearchField>
        <ListPageSearchField :label="t('用户名')">
          <n-input
            v-model:value="filters.username"
            clearable
            :placeholder="t('请输入用户名')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('显示名')">
          <n-input
            v-model:value="filters.display_name"
            clearable
            :placeholder="t('请输入显示名')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
        <ListPageSearchField :label="t('手机')">
          <n-input
            v-model:value="filters.phone"
            clearable
            :placeholder="t('请输入手机号')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
      </template>

      <template #search-extra>
        <ListPageSearchField :label="t('邮箱')">
          <n-input
            v-model:value="filters.email"
            clearable
            :placeholder="t('请输入邮箱')"
            @keyup.enter="searchEmployees"
          />
        </ListPageSearchField>
      </template>

      <template #actions>
        <n-button
          v-if="auth.hasButton('admin:rbac:employees:create')"
          type="primary"
          size="small"
          @click="openCreate"
          >{{ t('新增用户') }}</n-button
        >
      </template>

      <template #table>
        <n-data-table flex-height :columns="columns" :data="rows" striped />
      </template>

      <template #pagination>
        <n-pagination
          v-model:page="page"
          :page-size="pageSize"
          :item-count="itemCount"
          show-size-picker
          :page-sizes="[12, 24, 50]"
          @update:page="reload"
          @update:page-size="onPageSize"
        />
      </template>
    </ListPage>
  </section>

  <n-modal
    v-model:show="showModal"
    preset="card"
    :title="editingId ? t('编辑用户') : t('新增用户')"
    style="width: min(600px, 95vw)"
  >
    <n-form label-placement="left" :label-width="96">
      <n-form-item :label="t('用户名')">
        <n-input
          v-model:value="form.username"
          :disabled="!!editingId"
          :placeholder="t('登录账号')"
        />
      </n-form-item>
      <n-form-item v-if="!editingId" :label="t('密码')">
        <n-input
          v-model:value="form.password"
          type="password"
          show-password-on="click"
          :placeholder="t('初始密码')"
        />
      </n-form-item>
      <n-form-item :label="t('显示名')">
        <n-input v-model:value="form.display_name" :placeholder="t('可选，默认同用户名')" />
      </n-form-item>
      <n-form-item :label="t('头像 URL')">
        <n-input v-model:value="form.avatar" clearable :placeholder="t('可选，图片地址')" />
      </n-form-item>
      <n-form-item :label="t('手机号')">
        <n-input v-model:value="form.phone" clearable :placeholder="t('可选')" />
      </n-form-item>
      <n-form-item :label="t('邮箱')">
        <n-input v-model:value="form.email" clearable :placeholder="t('可选')" />
      </n-form-item>
      <n-form-item :label="t('扩展 attrs')">
        <n-input
          v-model:value="form.attrs_raw"
          type="textarea"
          :rows="6"
          :placeholder="t('JSON 对象，如 {&quot;dept&quot;:&quot;ops&quot;}')"
        />
      </n-form-item>
      <n-form-item v-if="editingId" :label="t('启用')">
        <n-switch v-model:value="form.is_active" />
      </n-form-item>
    </n-form>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showModal = false">{{ t('取消') }}</n-button>
        <n-button type="primary" @click="submitModal">{{ t('确定') }}</n-button>
      </n-space>
    </template>
  </n-modal>

  <n-modal
    v-model:show="showPwdModal"
    preset="card"
    :title="pwdTitle"
    style="width: min(480px, 95vw)"
  >
    <n-space vertical :size="14">
      <n-alert type="info" :bordered="false">
        {{ t('填写新密码即为') }}<strong>{{ t('修改密码') }}</strong
        >{{ t('；留空则为') }}<strong>{{ t('重置密码') }}</strong
        >{{ t('，系统将生成随机口令并在下方展示，请及时复制发给用户（仅本次可见）。') }}
      </n-alert>
      <n-form label-placement="left" :label-width="88">
        <n-form-item :label="t('新密码')">
          <n-input
            v-model:value="pwdForm.password"
            type="password"
            show-password-on="click"
            clearable
            :disabled="!!pwdResultPlain"
            :placeholder="t('留空则重置为随机密码')"
          />
        </n-form-item>
      </n-form>
      <template v-if="pwdResultPlain">
        <n-alert type="success" :bordered="false" :title="t('重置后的口令')">
          <n-space vertical :size="8" style="margin-top: 8px; width: 100%">
            <n-input readonly :value="pwdResultPlain" />
            <n-button type="primary" secondary size="small" @click="copyPwdResult">{{
              t('一键复制')
            }}</n-button>
          </n-space>
        </n-alert>
      </template>
    </n-space>
    <template #footer>
      <n-space justify="end">
        <n-button @click="closePwdModal">{{ pwdResultPlain ? t('关闭') : t('取消') }}</n-button>
        <n-button
          v-if="!pwdResultPlain"
          type="primary"
          :loading="pwdSubmitting"
          @click="submitPwdModal"
        >
          {{ t('确定') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>

  <n-modal
    v-model:show="showRoles"
    preset="card"
    :title="rolesModalTitle"
    style="width: min(520px, 95vw)"
  >
    <n-space vertical size="medium" style="width: 100%">
      <n-alert v-if="!auth.tenantId" type="warning" :bordered="false">
        {{ t('请先在布局右上角选择') }}<strong>{{ t('当前租户') }}</strong
        >{{ t('；权限按「租户 + 用户 JWT sub（iam_employees.id）」解析。') }}
      </n-alert>
      <n-alert v-else type="info" :bordered="false">
        {{ t('下列角色与「权限分配」页一致：写入') }}
        <code>iam_user_roles</code>
        {{
          t(
            '后，该用户重新登录即可获得对应菜单与接口权限（角色本身须在「角色管理」中配置权限码）。',
          )
        }}
      </n-alert>
      <n-alert
        v-if="auth.tenantId && canOpenRolesModal && !canSaveRoleBinding"
        type="warning"
        :bordered="false"
      >
        {{ t('当前账号仅有查看权限（') }}<code>{{ RBAC_EMPLOYEES_ASSIGN_ROLES }}</code>
        {{ t('或') }} <code>{{ RBAC_ASSIGNMENT_VIEW }}</code
        >{{ t('），保存需') }} <code>{{ RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE }}</code> {{ t('或') }}
        <code>{{ RBAC_ASSIGNMENT_MANAGE }}</code
        >。
      </n-alert>
      <n-spin :show="rolesLoading">
        <n-select
          v-model:value="selectedRoleIds"
          multiple
          filterable
          clearable
          :options="roleSelectOptions"
          :disabled="!canSaveRoleBinding || !auth.tenantId"
          :placeholder="t('选择租户内角色（可多选）')"
        />
      </n-spin>
    </n-space>
    <template #footer>
      <n-space justify="end">
        <n-button @click="showRoles = false">{{ t('关闭') }}</n-button>
        <n-button
          v-if="canSaveRoleBinding"
          type="primary"
          :loading="rolesSaving"
          :disabled="!auth.tenantId || !roleBindingSubject"
          @click="submitRoleBinding"
        >
          {{ t('保存绑定') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<script setup lang="ts">
import { t } from '@/i18n';

import { computed, h, onMounted, ref, withDirectives } from 'vue';
import { ListPage, ListPageSearchField } from '@/components/ListPage';
import {
  NAlert,
  NButton,
  NDataTable,
  NForm,
  NFormItem,
  NInput,
  NModal,
  NPagination,
  NPopconfirm,
  NSelect,
  NSpace,
  NSpin,
  NSwitch,
  useMessage,
  type DataTableColumns,
} from 'naive-ui';
import { permBtnDirective } from '@/directives/perm-btn';
import {
  RBAC_ASSIGNMENT_MANAGE,
  RBAC_ASSIGNMENT_VIEW,
  RBAC_EMPLOYEES_ASSIGN_ROLES,
  RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE,
  useIamRoleBinding,
} from '@/composables/useIamRoleBinding';
import { useAuthStore } from '@/stores/auth';
import {
  createEmployee,
  deleteEmployee,
  listEmployees,
  listTenants,
  setEmployeePassword,
  updateEmployee,
  type IamEmployee,
} from '@/modules/iam/api';

const message = useMessage();
const auth = useAuthStore();
const selectedTenant = ref(auth.tenantId);
const tenantOptions = ref<{ label: string; value: string }[]>([]);
const {
  canOpenRolesModal,
  canSaveRoleBinding,
  showRoles,
  roleBindingSubject,
  rolesLoading,
  rolesSaving,
  roleSelectOptions,
  selectedRoleIds,
  rolesModalTitle,
  openRolesModal,
  submitRoleBinding,
} = useIamRoleBinding(() => selectedTenant.value);

/** 与 compositor.canOpenRolesModal 一致；供表格渲染（避免 directive 只绑单码） */
const showRoleAssignBtn = computed(() => {
  const c = auth.permissionCodes;
  return (
    c.includes(RBAC_EMPLOYEES_ASSIGN_ROLES) ||
    c.includes(RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE) ||
    c.includes(RBAC_ASSIGNMENT_VIEW) ||
    c.includes(RBAC_ASSIGNMENT_MANAGE)
  );
});

const loading = ref(false);
const rows = ref<IamEmployee[]>([]);
const page = ref(1);
const pageSize = ref(12);
const itemCount = ref(0);
const filters = ref({
  username: '',
  display_name: '',
  phone: '',
  email: '',
});
const showModal = ref(false);
const editingId = ref('');
const form = ref({
  username: '',
  password: '',
  display_name: '',
  avatar: '',
  phone: '',
  email: '',
  attrs_raw: '{}',
  is_active: true,
});

const showPwdModal = ref(false);
const pwdSubmitting = ref(false);
const pwdTitle = ref(t('密码'));
const pwdResultPlain = ref('');
const pwdSubject = ref<IamEmployee | null>(null);
const pwdForm = ref({ password: '' });

function openPwdModal(row: IamEmployee) {
  pwdSubject.value = row;
  pwdTitle.value = t('密码 — {p0}', { p0: (row.display_name ?? '').trim() || row.username });
  pwdForm.value = { password: '' };
  pwdResultPlain.value = '';
  showPwdModal.value = true;
}

function closePwdModal() {
  const hadResult = Boolean(pwdResultPlain.value);
  showPwdModal.value = false;
  pwdSubject.value = null;
  pwdForm.value = { password: '' };
  pwdResultPlain.value = '';
  if (hadResult) void reload();
}

async function submitPwdModal() {
  const row = pwdSubject.value;
  if (!row) return;
  pwdSubmitting.value = true;
  try {
    const raw = pwdForm.value.password.trim();
    const body = raw ? { password: raw } : {};
    const res = await setEmployeePassword(row.id, body, selectedTenant.value.trim() || undefined);
    if (res.new_password) {
      pwdResultPlain.value = res.new_password;
      message.success(t('已重置密码，请复制并告知用户'));
    } else {
      message.success(t('密码已更新'));
      closePwdModal();
      await reload();
    }
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('操作失败'));
  } finally {
    pwdSubmitting.value = false;
  }
}

async function copyPwdResult() {
  const passwordText = pwdResultPlain.value;
  if (!passwordText) return;
  try {
    await navigator.clipboard.writeText(passwordText);
    message.success(t('已复制到剪贴板'));
  } catch {
    message.error(t('复制失败，请手动选中复制'));
  }
}

async function confirmDeleteEmployee(row: IamEmployee) {
  try {
    await deleteEmployee(row.id, selectedTenant.value.trim() || undefined);
    message.success(t('已删除'));
    await reload();
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('删除失败'));
  }
}

async function reload() {
  loading.value = true;
  try {
    const offset = (page.value - 1) * pageSize.value;
    const f = filters.value;
    const data = await listEmployees({
      limit: pageSize.value,
      offset,
      username: f.username.trim() || undefined,
      display_name: f.display_name.trim() || undefined,
      phone: f.phone.trim() || undefined,
      email: f.email.trim() || undefined,
      tenant_id: selectedTenant.value.trim() || undefined,
    });
    rows.value = data;
    itemCount.value =
      data.length < pageSize.value ? offset + data.length : offset + data.length + 1;
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('加载失败'));
  } finally {
    loading.value = false;
  }
}

function searchEmployees() {
  page.value = 1;
  void reload();
}

function resetSearch() {
  filters.value = { username: '', display_name: '', phone: '', email: '' };
  page.value = 1;
  void reload();
}

function onPageSize(n: number) {
  pageSize.value = n;
  page.value = 1;
  void reload();
}

function openCreate() {
  editingId.value = '';
  form.value = {
    username: '',
    password: '',
    display_name: '',
    avatar: '',
    phone: '',
    email: '',
    attrs_raw: '{}',
    is_active: true,
  };
  showModal.value = true;
}

function openEdit(row: IamEmployee) {
  editingId.value = row.id;
  form.value = {
    username: row.username,
    password: '',
    display_name: row.display_name,
    avatar: row.avatar ?? '',
    phone: row.phone ?? '',
    email: row.email ?? '',
    attrs_raw: JSON.stringify(row.attrs && typeof row.attrs === 'object' ? row.attrs : {}, null, 2),
    is_active: row.is_active,
  };
  showModal.value = true;
}

function permLink(text: string, perm: string, props: Record<string, unknown>) {
  return withDirectives(h('a', props, text), [[permBtnDirective, perm]]);
}

async function submitModal() {
  const u = form.value.username.trim();
  if (!editingId.value) {
    if (!u || !form.value.password.trim()) {
      message.warning(t('请填写用户名与密码'));
      return;
    }
  }
  let attrs: Record<string, unknown> = {};
  const raw = form.value.attrs_raw.trim();
  if (raw) {
    try {
      const parsed = JSON.parse(raw) as unknown;
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        message.warning(t('attrs 须为 JSON 对象'));
        return;
      }
      attrs = parsed as Record<string, unknown>;
    } catch {
      message.warning(t('attrs JSON 不正确'));
      return;
    }
  }
  try {
    if (editingId.value) {
      await updateEmployee(editingId.value, {
        display_name: form.value.display_name.trim() || undefined,
        is_active: form.value.is_active,
        avatar: form.value.avatar.trim() || undefined,
        phone: form.value.phone.trim() || undefined,
        email: form.value.email.trim() || undefined,
        attrs,
      });
      message.success(t('已保存'));
    } else {
      await createEmployee(
        {
          username: u,
          password: form.value.password.trim(),
          display_name: form.value.display_name.trim() || undefined,
          avatar: form.value.avatar.trim() || undefined,
          phone: form.value.phone.trim() || undefined,
          email: form.value.email.trim() || undefined,
          attrs,
        },
        selectedTenant.value.trim() || undefined,
      );
      message.success(t('已创建；可在本表「分配角色」为其绑定租户内角色'));
    }
    showModal.value = false;
    await reload();
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : t('保存失败'));
  }
}

function optStr(v: string | null | undefined) {
  return v && String(v).trim() ? String(v).trim() : '—';
}

const columns = computed<DataTableColumns<IamEmployee>>(() => [
  { title: t('用户名'), key: 'username', width: 140 },
  { title: t('显示名'), key: 'display_name', minWidth: 100 },
  {
    title: t('头像'),
    key: 'avatar',
    width: 56,
    render: (r) =>
      r.avatar
        ? h('img', {
            src: r.avatar,
            alt: '',
            style: 'width:32px;height:32px;border-radius:4px;object-fit:cover;',
          })
        : '—',
  },
  { title: t('手机'), key: 'phone', width: 120, render: (r) => optStr(r.phone) },
  {
    title: t('邮箱'),
    key: 'email',
    minWidth: 160,
    ellipsis: { tooltip: true },
    render: (r) => optStr(r.email),
  },
  {
    title: t('已设密码'),
    key: 'has_password',
    width: 88,
    render: (r) => (r.has_password ? t('是') : t('否')),
  },
  {
    title: t('启用'),
    key: 'is_active',
    width: 72,
    render: (r) => (r.is_active ? t('是') : t('否')),
  },
  {
    title: t('操作'),
    key: 'actions',
    width: 300,
    render: (r) =>
      h(
        NSpace,
        { size: 6, wrap: true },
        {
          default: () => {
            const cells: ReturnType<typeof h>[] = [
              permLink(t('编辑'), 'admin:rbac:employees:update', {
                style: 'cursor:pointer;color:#2080f0;',
                onClick: () => openEdit(r),
              }),
            ];
            if (showRoleAssignBtn.value) {
              cells.push(
                h(
                  NButton,
                  {
                    size: 'tiny',
                    type: 'primary',
                    secondary: true,
                    onClick: () =>
                      void openRolesModal({
                        id: r.id,
                        username: r.username,
                        label: (r.display_name ?? '').trim() || r.username,
                      }),
                  },
                  () => t('角色分配'),
                ),
              );
            }
            cells.push(
              withDirectives(
                h(
                  NButton,
                  {
                    size: 'tiny',
                    type: 'primary',
                    secondary: true,
                    onClick: () => openPwdModal(r),
                  },
                  () => t('密码'),
                ),
                [[permBtnDirective, 'admin:rbac:employees:password']],
              ),
            );
            cells.push(
              h(
                NPopconfirm,
                {
                  onPositiveClick: () => {
                    void confirmDeleteEmployee(r);
                    return true;
                  },
                },
                {
                  trigger: () =>
                    withDirectives(
                      h(NButton, { size: 'tiny', type: 'error', secondary: true }, () => t('删除')),
                      [[permBtnDirective, 'admin:rbac:employees:delete']],
                    ),
                  default: () =>
                    t('确认删除该用户？将清除其在本租户下的角色绑定与管理员关联，且不可恢复。'),
                },
              ),
            );
            return cells;
          },
        },
      ),
  },
]);

onMounted(async () => {
  if (!auth.tenantId) {
    try {
      const tenants = await listTenants();
      tenantOptions.value = tenants.map((t) => ({ label: t.name, value: t.id }));
      selectedTenant.value = tenants[0]?.id || '';
    } catch (e) {
      message.error(String(e));
    }
  }
  await reload();
});
</script>
