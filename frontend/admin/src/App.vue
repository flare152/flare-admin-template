<template>
  <n-config-provider
    :theme="theme"
    :locale="zhCN"
    :date-locale="dateZhCN"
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
  zhCN,
  dateZhCN,
  darkTheme,
  type GlobalThemeOverrides,
} from 'naive-ui';
import { useUiStore } from '@/stores/ui';

const ui = useUiStore();
const { isDark, accentPreset } = storeToRefs(ui);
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

/** Naive 浅色 common 默认绿（见 naive-ui `_styles/common/light`） */
const GREEN_COMMON = {
  primaryColor: '#315de5',
  primaryColorHover: '#4b7cff',
  primaryColorPressed: '#244abf',
  primaryColorSuppl: '#4b7cff',
} as const;

/** 品牌蓝（与原先管理端一致） */
const BLUE_COMMON = {
  primaryColor: '#2563eb',
  primaryColorHover: '#1d4ed8',
  primaryColorPressed: '#1e3a8a',
  primaryColorSuppl: '#6366f1',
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
    : accentPreset.value === 'blue'
      ? { ...BLUE_COMMON }
      : { ...GREEN_COMMON },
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
