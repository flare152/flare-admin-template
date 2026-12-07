<script setup lang="ts">
import { h } from 'vue';
import { useRouter } from 'vue-router';
import { NIcon, type MenuOption } from 'naive-ui';
import {
  SearchOutline,
  SunnyOutline,
  MoonOutline,
  LogOutOutline,
  PersonOutline,
  MenuOutline,
} from '@vicons/ionicons5';
import { t } from '@/i18n';
import { useAuthStore } from '@/stores/auth';
import { usePreferencesStore } from '@/stores/preferences';
import type { LayoutMode } from '@/utils/preferences';
import { useSavePreferences } from '@/viewmodels/layout/useSavePreferences';
import { useSignOut } from '@/viewmodels/layout/useSignOut';
import LanguageSelect from '../LanguageSelect.vue';

/** The top bar; spans the window in top and mix layouts, sits right of the side menu otherwise. */
defineProps<{
  layout: LayoutMode;
  hasSider: boolean;
  menu: MenuOption[];
  menuValue: string;
  /** Section and page title; `null` hides the breadcrumb. */
  crumb: { section: string; title: string } | null;
}>();
const emit = defineEmits<{ toggle: []; select: [key: string]; search: [] }>();
const auth = useAuthStore(),
  preferences = usePreferencesStore(),
  router = useRouter(),
  savePreferences = useSavePreferences(),
  signOut = useSignOut();
const toggleTheme = () => savePreferences({ theme: preferences.isDark ? 'light' : 'dark' });
const userOptions = () => [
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
];
</script>

<template>
  <n-layout-header bordered class="topbar">
    <div class="topbar-left">
      <div v-if="layout !== 'side'" class="brand brand--inline">
        <span class="brand-symbol">F</span><strong>{{ auth.siteName }}</strong>
      </div>
      <n-button
        v-if="hasSider"
        quaternary
        circle
        :aria-label="t('navigation.toggle')"
        @click="emit('toggle')"
        ><n-icon :component="MenuOutline"
      /></n-button>
      <n-menu
        v-if="layout !== 'side'"
        mode="horizontal"
        responsive
        class="topbar-menu"
        :options="menu"
        :value="menuValue"
        @update:value="(key: string) => emit('select', key)"
      />
      <span v-else-if="crumb" class="breadcrumb"
        >{{ crumb.section }} <span>/</span> <strong>{{ crumb.title }}</strong></span
      >
    </div>
    <n-space align="center" :size="4" :wrap="false"
      ><n-button quaternary :aria-label="t('navigation.search')" @click="emit('search')"
        ><template #icon><n-icon :component="SearchOutline" /></template
        ><span class="topbar-search-label">{{ t('navigation.search') }}</span></n-button
      ><n-button quaternary circle :aria-label="t('navigation.toggleTheme')" @click="toggleTheme"
        ><n-icon :component="preferences.isDark ? SunnyOutline : MoonOutline" /></n-button
      ><LanguageSelect /><n-dropdown
        trigger="click"
        :options="userOptions()"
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
</template>

<style scoped>
.topbar-left {
  min-width: 0;
  flex: 1;
}
.topbar-menu {
  flex: 1;
  min-width: 0;
}
.brand--inline {
  height: auto;
  padding: 0 8px 0 0;
  flex-shrink: 0;
}
.brand--inline .brand-symbol {
  min-width: 30px;
  height: 32px;
  font-size: 18px;
}
.brand--inline strong {
  white-space: nowrap;
}
@media (max-width: 600px) {
  .topbar-search-label,
  .topbar-user-name {
    display: none;
  }
}
</style>
