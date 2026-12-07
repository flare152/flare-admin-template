<script setup lang="ts">
import { NButton, NDropdown, NIcon } from 'naive-ui';
import { LanguageOutline } from '@vicons/ionicons5';
import { languages, locale, t } from '@/i18n';
import { useSavePreferences } from '@/viewmodels/layout/useSavePreferences';
const savePreferences = useSavePreferences();
const options = Object.entries(languages).map(([key, language]) => ({
  key,
  label: language.label,
}));
const select = (key: string) => savePreferences({ locale: key });
</script>
<template>
  <n-dropdown trigger="click" :options="options" :value="locale" @select="select">
    <n-button quaternary circle :aria-label="t('language.select')" :title="t('language.select')">
      <n-icon :component="LanguageOutline" :size="18" />
    </n-button>
  </n-dropdown>
</template>
