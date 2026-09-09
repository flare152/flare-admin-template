<template>
  <n-config-provider
    :theme="theme"
    :locale="currentLanguage.ui"
    :date-locale="currentLanguage.date"
    :theme-overrides="themeOverrides"
  >
    <n-global-style />
    <n-message-provider>
      <n-dialog-provider>
        <router-view />
      </n-dialog-provider>
    </n-message-provider>
  </n-config-provider>
</template>

<script setup lang="ts">
import { computed, watch } from 'vue';
import { storeToRefs } from 'pinia';
import {
  NConfigProvider,
  NDialogProvider,
  NGlobalStyle,
  NMessageProvider,
  darkTheme,
  type GlobalThemeOverrides,
} from 'naive-ui';
import { currentLanguage } from '@/i18n';
import { useUiStore } from '@/stores/ui';

const ui = useUiStore();
const { isDark } = storeToRefs(ui);
const theme = computed(() => (isDark.value ? darkTheme : null));

watch(
  isDark,
  (d) => {
    if (typeof document !== 'undefined') {
      document.documentElement.classList.toggle('admin-theme-dark', d);
    }
  },
  { immediate: true },
);

/** Flare 品牌色；主题开关只改变明暗。 */
const BRAND_COMMON = {
  primaryColor: '#315de5',
  primaryColorHover: '#4b7cff',
  primaryColorPressed: '#244abf',
  primaryColorSuppl: '#4b7cff',
} as const;

const themeOverrides = computed<GlobalThemeOverrides>(() => ({
  common: isDark.value
    ? {
        primaryColor: '#8fa7ff',
        primaryColorHover: '#aec0ff',
        primaryColorPressed: '#708bea',
        primaryColorSuppl: '#8fa7ff',
        bodyColor: '#101927',
        cardColor: '#172236',
        modalColor: '#172236',
        tableColor: '#172236',
        inputColor: '#101927',
        actionColor: '#1e2e45',
      }
    : { ...BRAND_COMMON },
}));
</script>

<style>
html,
body,
#app {
  height: 100%;
  margin: 0;
  overflow: hidden;
}
</style>
