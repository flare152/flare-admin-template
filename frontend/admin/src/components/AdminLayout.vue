<script setup lang="ts">
import { t, menuLabel } from '@/i18n';

import AppHeader from './layout/AppHeader.vue';
import TabBar from './layout/TabBar.vue';
import { namedView } from './layout/namedView';
import { computed, h, onScopeDispose, ref, watch, type Component } from 'vue';
import { useRoute, useRouter, RouterLink } from 'vue-router';
import { NIcon, type MenuOption } from 'naive-ui';
import { GridOutline, PersonOutline } from '@vicons/ionicons5';
import { useAuthStore } from '@/stores/auth';
import { usePreferencesStore } from '@/stores/preferences';
import { useTabsStore } from '@/stores/tabs';
import { visibleMenu, type AdminMenuNode } from '@/router/menu';
import { appConfig } from '@/config';
const auth = useAuthStore(),
  preferences = usePreferencesStore(),
  tabs = useTabsStore(),
  route = useRoute(),
  router = useRouter();
const narrowQuery = window.matchMedia('(max-width: 900px)');
const narrow = ref(narrowQuery.matches);
const onNarrow = (e: MediaQueryListEvent) => (narrow.value = e.matches);
narrowQuery.addEventListener('change', onNarrow);
onScopeDispose(() => narrowQuery.removeEventListener('change', onNarrow));
const collapsed = ref(narrow.value),
  search = ref(''),
  showSearch = ref(false);
/** Narrow screens always use the side menu, collapsed to icons. */
const layout = computed(() => (narrow.value ? 'side' : preferences.current.layout));

function build(nodes: AdminMenuNode[]): MenuOption[] {
  return nodes.map((n) => ({
    key: n.route_name || n.key,
    icon: () => h(NIcon, { component: n.icon }),
    label: n.route_name
      ? () => h(RouterLink, { to: { name: n.route_name! } }, () => menuLabel(n))
      : menuLabel(n),
    children: n.children?.length ? build(n.children) : undefined,
  }));
}
function flatten(nodes: AdminMenuNode[]): AdminMenuNode[] {
  return nodes.flatMap((n) => [n, ...flatten(n.children || [])]);
}
const menuTree = computed(() => visibleMenu(auth.can, !!auth.tenantId));
const all = computed(() => flatten(menuTree.value));
/** The top-level entry holding the current page. */
const activeTop = computed(() =>
  menuTree.value.find(
    (n) =>
      n.route_name === route.name ||
      flatten(n.children || []).some((c) => c.route_name === route.name),
  ),
);
const siderNodes = computed(() =>
  layout.value === 'mix' ? (activeTop.value?.children ?? []) : menuTree.value,
);
const hasSider = computed(() => layout.value !== 'top' && siderNodes.value.length > 0);
const siderMenu = computed(() => build(siderNodes.value));
/** Top layout: the whole tree; mix layout: one item per top-level entry. */
const headerMenu = computed<MenuOption[]>(() =>
  layout.value === 'top'
    ? build(menuTree.value)
    : menuTree.value.map((n) => ({
        key: n.key,
        icon: () => h(NIcon, { component: n.icon }),
        label: menuLabel(n),
      })),
);
const headerValue = computed(() =>
  layout.value === 'top' ? String(route.name || '') : (activeTop.value?.key ?? ''),
);
function selectMenu(key: string) {
  const top = layout.value === 'mix' ? menuTree.value.find((n) => n.key === key) : undefined;
  // A mix-layout group opens its first page.
  const target = top
    ? (top.route_name ?? flatten(top.children || []).find((c) => c.route_name)?.route_name)
    : key;
  if (target && router.hasRoute(target) && route.name !== target)
    void router.push({ name: target });
}

const title = computed(
  () => menuLabel(all.value.find((n) => n.route_name === route.name)) || t('navigation.profile'),
);
const section = computed(
  () =>
    menuLabel(
      menuTree.value.find((n) =>
        flatten(n.children || []).some((c) => c.route_name === route.name),
      ),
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
  [() => route.name, menuTree],
  () => {
    const parent = activeTop.value;
    if (parent && !expanded.value.includes(parent.key)) expanded.value.push(parent.key);
  },
  { immediate: true },
);
const hits = computed(() =>
  all.value.filter(
    (n) => n.route_name && menuLabel(n).toLowerCase().includes(search.value.toLowerCase()),
  ),
);

// Page tabs: one per route; only the profile page lives outside the menu.
const PROFILE = 'rbac-my-profile';
function page(name: string): { title: string; icon: Component } | null {
  if (name === PROFILE) return { title: t('navigation.profile'), icon: PersonOutline };
  const node = all.value.find((n) => n.route_name === name);
  return node ? { title: menuLabel(node), icon: node.icon } : null;
}
watch(
  () => route.fullPath,
  () => {
    const name = String(route.name ?? '');
    if (page(name)) tabs.visit(name, route.fullPath);
  },
  { immediate: true },
);
const removeBefore = router.beforeEach(async (to, from) => {
  if (to.name !== from.name) await tabs.beforeNavigate(String(to.name ?? ''));
});
const removeAfter = router.afterEach((to) => tabs.afterNavigate(String(to.name ?? '')));
onScopeDispose(() => {
  removeBefore();
  removeAfter();
});

const header = computed(() => ({
  layout: layout.value,
  hasSider: hasSider.value,
  menu: headerMenu.value,
  menuValue: headerValue.value,
  crumb: preferences.current.show_breadcrumb
    ? { section: section.value, title: title.value }
    : null,
}));
const headerEvents = {
  toggle: () => (collapsed.value = !collapsed.value),
  select: selectMenu,
  search: () => (showSearch.value = true),
};
</script>
<template>
  <n-layout
    class="app-layout"
    :class="{
      'app-layout--tabs': preferences.current.show_tabs,
      'app-layout--stacked': layout !== 'side',
    }"
  >
    <AppHeader v-if="layout !== 'side'" v-bind="header" v-on="headerEvents" />
    <n-layout :has-sider="hasSider" class="app-body">
      <n-layout-sider
        v-if="hasSider"
        bordered
        collapse-mode="width"
        :collapsed-width="64"
        :width="216"
        :collapsed="collapsed"
        class="sidebar"
      >
        <div v-if="layout === 'side'" class="brand">
          <span class="brand-symbol">F</span>
          <div v-if="!collapsed">
            <strong>{{ auth.siteName }}</strong
            ><small>{{ appConfig.subtitle }}</small>
          </div>
        </div>
        <n-menu
          :options="siderMenu"
          :value="String(route.name || '')"
          :collapsed="collapsed"
          :collapsed-width="64"
          v-model:expanded-keys="expanded"
          @update:value="selectMenu"
        />
        <div v-if="!collapsed && layout === 'side'" class="sidebar-foot">
          {{ appConfig.name }}
        </div>
      </n-layout-sider>
      <n-layout class="main-layout">
        <AppHeader v-if="layout === 'side'" v-bind="header" v-on="headerEvents" />
        <TabBar v-if="preferences.current.show_tabs" :page="page" />
        <n-layout-content class="content"
          ><router-view v-slot="{ Component, route: current }"
            ><keep-alive :include="tabs.cachedNames" :max="10"
              ><component
                :is="namedView(String(current.name))"
                v-if="Component"
                :key="tabs.viewKey(String(current.name))"
                ><component :is="Component" /></component></keep-alive
            ><n-result
              v-if="!Component"
              status="403"
              :title="t('navigation.noFeatures')"
              :description="t('navigation.roleRequired')"
              style="padding-top: 15vh" /></router-view
        ></n-layout-content>
      </n-layout>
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
