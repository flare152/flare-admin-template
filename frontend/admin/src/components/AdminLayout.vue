<script setup lang="ts">
import { computed, h, ref, watch } from 'vue';
import { useRoute, useRouter, RouterLink } from 'vue-router';
import { NIcon, useMessage, type MenuOption } from 'naive-ui';
import {
  GridOutline,
  SettingsOutline,
  PeopleOutline,
  ShieldCheckmarkOutline,
  BookOutline,
  TimeOutline,
  DocumentTextOutline,
  FolderOpenOutline,
  KeyOutline,
  BusinessOutline,
  SearchOutline,
  SunnyOutline,
  MoonOutline,
  LogOutOutline,
  PersonOutline,
  MenuOutline,
} from '@vicons/ionicons5';
import { useAuthStore } from '@/stores/auth';
import { useUiStore } from '@/stores/ui';
import { revokeSession, type AdminMenuNode } from '@/api/admin';
import { appConfig } from '@/config';
const auth = useAuthStore(),
  ui = useUiStore(),
  route = useRoute(),
  router = useRouter(),
  message = useMessage();
const collapsed = ref(window.matchMedia('(max-width: 900px)').matches),
  search = ref(''),
  showSearch = ref(false);
const menuIcons: Record<string, typeof GridOutline> = {
  'rbac-employees': PeopleOutline,
  'rbac-roles': ShieldCheckmarkOutline,
  'rbac-permissions': KeyOutline,
  'rbac-tenants': BusinessOutline,
  'admin:system': SettingsOutline,
  'admin:rbac': ShieldCheckmarkOutline,
  settings: SettingsOutline,
  dictionaries: BookOutline,
  jobs: TimeOutline,
  files: FolderOpenOutline,
  'operation-logs': DocumentTextOutline,
};
function build(nodes: AdminMenuNode[]): MenuOption[] {
  return nodes.map((n) => ({
    key: n.route_name || n.key,
    icon: () => h(NIcon, { component: menuIcons[n.route_name || n.key] || GridOutline }),
    label: n.route_name
      ? () => h(RouterLink, { to: { name: n.route_name! } }, () => n.label)
      : n.label,
    children: n.children?.length ? build(n.children) : undefined,
  }));
}
const menus = computed(() => build(auth.menuTree));
function flatten(nodes: AdminMenuNode[]): AdminMenuNode[] {
  return nodes.flatMap((n) => [n, ...flatten(n.children || [])]);
}
const all = computed(() => flatten(auth.menuTree));
const title = computed(
  () => all.value.find((n) => n.route_name === route.name)?.label || '个人资料',
);
const section = computed(
  () =>
    auth.menuTree.find((n) => flatten(n.children || []).some((c) => c.route_name === route.name))
      ?.label || '管理中心',
);
const expanded = ref<string[]>([]);
watch(
  [() => route.name, () => auth.menuTree],
  () => {
    const parent = auth.menuTree.find((n) =>
      flatten(n.children || []).some((c) => c.route_name === route.name),
    );
    if (parent && !expanded.value.includes(parent.key)) expanded.value.push(parent.key);
  },
  { immediate: true },
);
const hits = computed(() =>
  all.value.filter((n) => n.route_name && n.label.includes(search.value)),
);
async function signOut() {
  try {
    await revokeSession();
  } catch {
    message.warning('连接暂不可用，本地登录状态已清除');
  } finally {
    auth.logout();
    await router.replace('/login');
  }
}
</script>
<template>
  <n-layout has-sider class="app-layout">
    <n-layout-sider
      bordered
      collapse-mode="width"
      :collapsed-width="64"
      :width="232"
      :collapsed="collapsed"
      class="sidebar"
    >
      <div class="brand">
        <span class="brand-symbol">F</span>
        <div v-if="!collapsed">
          <strong>{{ auth.siteName }}</strong
          ><small>{{ appConfig.subtitle }}</small>
        </div>
      </div>
      <div v-if="!collapsed" class="workspace-label">
        <span class="status-dot"></span
        >{{
          auth.appMode === 'single'
            ? '应用工作空间'
            : auth.tenantId
              ? '租户工作空间'
              : '平台管理空间'
        }}
      </div>
      <div v-if="!collapsed" class="navigation-caption">工作空间导航</div>
      <n-menu
        :options="menus"
        :value="String(route.name || '')"
        :collapsed="collapsed"
        :collapsed-width="64"
        v-model:expanded-keys="expanded"
        @update:value="
          (key: string) => {
            if (router.hasRoute(key) && route.name !== key) router.push({ name: key });
          }
        "
      />
      <div v-if="!collapsed" class="sidebar-foot">Flare Console <span>v0.1</span></div>
    </n-layout-sider>
    <n-layout class="main-layout">
      <n-layout-header bordered class="topbar">
        <div class="topbar-left">
          <n-button quaternary circle aria-label="折叠菜单" @click="collapsed = !collapsed"
            ><n-icon :component="MenuOutline" /></n-button
          ><span class="breadcrumb"
            >{{ section }} <span>/</span> <strong>{{ title }}</strong></span
          >
        </div>
        <n-space align="center"
          ><n-button quaternary @click="showSearch = true"
            ><template #icon><n-icon :component="SearchOutline" /></template>搜索菜单</n-button
          ><n-button quaternary circle aria-label="切换主题" @click="ui.toggleTheme()"
            ><n-icon :component="ui.isDark ? SunnyOutline : MoonOutline" /></n-button
          ><n-dropdown
            trigger="click"
            :options="[
              {
                label: '个人资料',
                key: 'profile',
                icon: () => h(NIcon, { component: PersonOutline }),
              },
              {
                label: '退出登录',
                key: 'logout',
                icon: () => h(NIcon, { component: LogOutOutline }),
              },
            ]"
            @select="(k: string) => (k === 'logout' ? signOut() : router.push('/rbac/profile'))"
            ><n-button quaternary
              ><n-avatar round :size="28" style="margin-right: 8px">{{
                auth.meName.slice(0, 1)
              }}</n-avatar
              >{{ auth.meName }}</n-button
            ></n-dropdown
          ></n-space
        >
      </n-layout-header>
      <n-layout-content class="content"
        ><router-view v-slot="{ Component }"
          ><component :is="Component" v-if="Component" /><n-result
            v-else
            status="403"
            title="尚未分配功能权限"
            description="请联系租户管理员分配角色后重新登录。"
            style="padding-top: 15vh" /></router-view
      ></n-layout-content>
    </n-layout>
  </n-layout>
  <n-modal v-model:show="showSearch" preset="card" title="搜索菜单" style="width: min(560px, 94vw)"
    ><n-input v-model:value="search" placeholder="输入功能名称" autofocus /><n-list
      hoverable
      clickable
      ><n-list-item
        v-for="n in hits"
        :key="n.key"
        @click="
          router.push({ name: n.route_name });
          showSearch = false;
        "
        ><n-icon :component="GridOutline" /> {{ n.label }}</n-list-item
      ></n-list
    ><n-empty v-if="!hits.length" description="没有匹配菜单"
  /></n-modal>
</template>
