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
import { currentLanguage, resolveLocale, setLocale } from '@/i18n';
import { usePreferencesStore } from '@/stores/preferences';
import { shade } from '@/utils/preferences';

const preferences = usePreferencesStore();
const { isDark, current } = storeToRefs(preferences);
const theme = computed(() => (isDark.value ? darkTheme : null));
watch(
  () => current.value.locale,
  (value) => setLocale(resolveLocale(value)),
  { immediate: true },
);

/** The primary color in the current mode: dark mode lifts it for contrast on dark surfaces. */
const primary = computed(() => {
  const base = current.value.primary_color;
  return isDark.value
    ? { color: shade(base, 0.45), hover: shade(base, 0.6), pressed: shade(base, 0.3) }
    : { color: base, hover: shade(base, 0.15), pressed: shade(base, -0.15) };
});
watch(
  [isDark, primary],
  ([dark, colors]) => {
    if (typeof document === 'undefined') return;
    document.documentElement.classList.toggle('admin-theme-dark', dark);
    document.documentElement.style.setProperty('--console-blue', colors.color);
  },
  { immediate: true },
);

const DARK_SURFACES = {
  bodyColor: '#101927',
  cardColor: '#172236',
  modalColor: '#172236',
  tableColor: '#172236',
  inputColor: '#101927',
  actionColor: '#1e2e45',
} as const;
/** Compact tables: smaller cell padding only, so every list follows without per-page props. */
const COMPACT_TABLE = {
  thPaddingSmall: '4px 8px',
  tdPaddingSmall: '4px 8px',
  thPaddingMedium: '6px 10px',
  tdPaddingMedium: '6px 10px',
  thPaddingLarge: '8px 12px',
  tdPaddingLarge: '8px 12px',
} as const;

const themeOverrides = computed<GlobalThemeOverrides>(() => ({
  common: {
    primaryColor: primary.value.color,
    primaryColorHover: primary.value.hover,
    primaryColorPressed: primary.value.pressed,
    primaryColorSuppl: primary.value.hover,
    ...(isDark.value ? DARK_SURFACES : {}),
  },
  DataTable: current.value.density === 'compact' ? COMPACT_TABLE : {},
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
