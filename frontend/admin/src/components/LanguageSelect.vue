<script setup lang="ts">
import { NButton, NDropdown, NIcon } from 'naive-ui';
import { LanguageOutline } from '@vicons/ionicons5';
import { languages, locale, setLocale, t } from '@/i18n';
const options = Object.entries(languages).map(([key, language]) => ({
  key,
  label: language.label,
}));
</script>
<template>
  <n-dropdown trigger="click" :options="options" :value="locale" @select="setLocale">
    <n-button quaternary circle :aria-label="t('language.select')" :title="t('language.select')">
      <n-icon :component="LanguageOutline" :size="18" />
    </n-button>
  </n-dropdown>
</template>
