<script setup lang="ts">
import { t, menuLabel } from '@/i18n';

import LanguageSelect from './LanguageSelect.vue';
import { computed, h, ref, watch } from 'vue';
import { useRoute, useRouter, RouterLink } from 'vue-router';
import { NIcon, useMessage, type MenuOption } from 'naive-ui';
import {
  GridOutline,
  CubeOutline,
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
  'admin:examples': CubeOutline,
  assets: CubeOutline,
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
      ? () => h(RouterLink, { to: { name: n.route_name! } }, () => menuLabel(n))
      : menuLabel(n),
    children: n.children?.length ? build(n.children) : undefined,
  }));
}
const menus = computed(() => build(auth.menuTree));
function flatten(nodes: AdminMenuNode[]): AdminMenuNode[] {
  return nodes.flatMap((n) => [n, ...flatten(n.children || [])]);
}
const all = computed(() => flatten(auth.menuTree));
const title = computed(
  () => menuLabel(all.value.find((n) => n.route_name === route.name)) || t('navigation.profile'),
);
const section = computed(
  () =>
    menuLabel(
      auth.menuTree.find((n) => flatten(n.children || []).some((c) => c.route_name === route.name)),
    ) || t('navigation.administration'),
);
watch(
  [title, () => auth.siteName],
  () => {
    document.title = `${title.value} · ${auth.siteName}`;
  },
  { immediate: true },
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
  all.value.filter(
    (n) => n.route_name && menuLabel(n).toLowerCase().includes(search.value.toLowerCase()),
  ),
);
async function signOut() {
  try {
    await revokeSession();
  } catch {
    message.warning(t('auth.localSignOut'));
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
      :width="216"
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
          <n-button
            quaternary
            circle
            :aria-label="t('navigation.toggle')"
            @click="collapsed = !collapsed"
            ><n-icon :component="MenuOutline" /></n-button
          ><span class="breadcrumb"
            >{{ section }} <span>/</span> <strong>{{ title }}</strong></span
          >
        </div>
        <n-space align="center" :size="4" :wrap="false"
          ><n-button quaternary :aria-label="t('navigation.search')" @click="showSearch = true"
            ><template #icon><n-icon :component="SearchOutline" /></template
            ><span class="topbar-search-label">{{ t('navigation.search') }}</span></n-button
          ><n-button
            quaternary
            circle
            :aria-label="t('navigation.toggleTheme')"
            @click="ui.toggleTheme()"
            ><n-icon :component="ui.isDark ? SunnyOutline : MoonOutline" /></n-button
          ><LanguageSelect /><n-dropdown
            trigger="click"
            :options="[
              {
                label: t('navigation.profile'),
                key: 'profile',
                icon: () => h(NIcon, { component: PersonOutline }),
              },
              {
                label: t('navigation.signOut'),
                key: 'logout',
                icon: () => h(NIcon, { component: LogOutOutline }),
              },
            ]"
            @select="(k: string) => (k === 'logout' ? signOut() : router.push('/rbac/profile'))"
            ><n-button quaternary :aria-label="auth.meName"
              ><n-avatar round :size="28" style="margin-right: 8px">{{
                auth.meName.slice(0, 1)
              }}</n-avatar
              ><span class="topbar-user-name">{{ auth.meName }}</span></n-button
            ></n-dropdown
          ></n-space
        >
      </n-layout-header>
      <n-layout-content class="content"
        ><router-view v-slot="{ Component }"
          ><component :is="Component" v-if="Component" /><n-result
            v-else
            status="403"
            :title="t('navigation.noFeatures')"
            :description="t('navigation.roleRequired')"
            style="padding-top: 15vh" /></router-view
      ></n-layout-content>
    </n-layout>
  </n-layout>
  <n-modal
    v-model:show="showSearch"
    preset="card"
    :title="t('navigation.search')"
    style="width: min(560px, 94vw)"
    ><n-input
      v-model:value="search"
      :placeholder="t('navigation.searchPlaceholder')"
      autofocus /><n-list hoverable clickable
      ><n-list-item
        v-for="n in hits"
        :key="n.key"
        @click="
          router.push({ name: n.route_name });
          showSearch = false;
        "
        ><n-icon :component="GridOutline" /> {{ menuLabel(n) }}</n-list-item
      ></n-list
    ><n-empty v-if="!hits.length" :description="t('navigation.noMatches')"
  /></n-modal>
</template>

<style scoped>
@media (max-width: 600px) {
  .topbar-search-label,
  .topbar-user-name {
    display: none;
  }
}
</style>
