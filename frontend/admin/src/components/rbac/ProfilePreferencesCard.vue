<script setup lang="ts">
import { computed } from 'vue';
import {
  NButton,
  NCard,
  NColorPicker,
  NForm,
  NFormItem,
  NPopconfirm,
  NRadioButton,
  NRadioGroup,
  NSelect,
  NSwitch,
  NText,
} from 'naive-ui';
import { languages, t } from '@/i18n';
import { appConfig } from '@/config';
import { usePreferencesStore } from '@/stores/preferences';
import type { LayoutMode } from '@/utils/preferences';
import { useSavePreferences } from '@/viewmodels/layout/useSavePreferences';

const preferences = usePreferencesStore();
const save = useSavePreferences();
const current = computed(() => preferences.current);
const layouts: LayoutMode[] = ['side', 'top', 'mix'];
const layoutLabel = (mode: LayoutMode) =>
  t(
    mode === 'side'
      ? 'preferences.layoutSide'
      : mode === 'top'
        ? 'preferences.layoutTop'
        : 'preferences.layoutMix',
  );
const languageOptions = computed(() => [
  { label: t('preferences.languageAuto'), value: 'auto' },
  ...Object.entries(languages).map(([value, language]) => ({ label: language.label, value })),
]);
function pickColor(value: string) {
  const color = value.toLowerCase().slice(0, 7);
  if (/^#[0-9a-f]{6}$/.test(color)) void save({ primary_color: color });
}
</script>

<template>
  <n-card :title="t('preferences.title')" size="small" class="preferences-card">
    <template #header-extra>
      <n-popconfirm @positive-click="save('defaults')">
        <template #trigger>
          <n-button size="small">{{ t('preferences.reset') }}</n-button>
        </template>
        {{ t('preferences.resetConfirm') }}
      </n-popconfirm>
    </template>
    <n-text depth="3" class="preferences-card__intro">{{ t('preferences.description') }}</n-text>
    <n-form label-placement="left" :label-width="128" class="preferences-card__form">
      <h3 class="preferences-card__group">{{ t('preferences.appearance') }}</h3>
      <n-form-item :label="t('preferences.theme')">
        <n-radio-group
          :value="current.theme"
          size="small"
          :aria-label="t('preferences.theme')"
          @update:value="(theme) => save({ theme })"
        >
          <n-radio-button value="light">{{ t('preferences.themeLight') }}</n-radio-button>
          <n-radio-button value="dark">{{ t('preferences.themeDark') }}</n-radio-button>
          <n-radio-button value="system">{{ t('preferences.themeSystem') }}</n-radio-button>
        </n-radio-group>
      </n-form-item>
      <n-form-item :label="t('preferences.primaryColor')">
        <div class="preferences-card__colors">
          <button
            v-for="color in appConfig.primaryColors"
            :key="color"
            type="button"
            class="preferences-card__swatch"
            :class="{ 'preferences-card__swatch--active': current.primary_color === color }"
            :style="{ background: color }"
            :aria-label="t('preferences.colorPreset', { color })"
            :aria-pressed="current.primary_color === color"
            @click="save({ primary_color: color })"
          />
          <!-- NColorPicker passes no attributes to its root; its box sets the width and label. -->
          <span
            class="preferences-card__picker"
            role="group"
            :aria-label="t('preferences.customColor')"
          >
            <n-color-picker
              size="small"
              :value="current.primary_color"
              :modes="['hex']"
              :show-alpha="false"
              @update:value="pickColor"
            />
          </span>
        </div>
      </n-form-item>
      <n-form-item :label="t('preferences.density')">
        <n-radio-group
          :value="current.density"
          size="small"
          :aria-label="t('preferences.density')"
          @update:value="(density) => save({ density })"
        >
          <n-radio-button value="comfortable">{{
            t('preferences.densityComfortable')
          }}</n-radio-button>
          <n-radio-button value="compact">{{ t('preferences.densityCompact') }}</n-radio-button>
        </n-radio-group>
      </n-form-item>

      <h3 class="preferences-card__group">{{ t('preferences.layout') }}</h3>
      <n-form-item :label="t('preferences.layoutMode')">
        <div
          class="preferences-card__layouts"
          role="radiogroup"
          :aria-label="t('preferences.layoutMode')"
        >
          <button
            v-for="mode in layouts"
            :key="mode"
            type="button"
            role="radio"
            class="preferences-card__layout"
            :class="{ 'preferences-card__layout--active': current.layout === mode }"
            :aria-checked="current.layout === mode"
            @click="save({ layout: mode })"
          >
            <span class="layout-sketch" :class="`layout-sketch--${mode}`" aria-hidden="true">
              <i class="layout-sketch__top" /><i class="layout-sketch__side" /><i
                class="layout-sketch__body"
              />
            </span>
            <span>{{ layoutLabel(mode) }}</span>
          </button>
        </div>
      </n-form-item>
      <n-form-item :label="t('preferences.breadcrumb')" :feedback="t('preferences.breadcrumbHelp')">
        <n-switch
          :value="current.show_breadcrumb"
          :aria-label="t('preferences.breadcrumb')"
          :disabled="current.layout !== 'side'"
          @update:value="(show_breadcrumb: boolean) => save({ show_breadcrumb })"
        />
      </n-form-item>

      <h3 class="preferences-card__group">{{ t('preferences.tabs') }}</h3>
      <n-form-item :label="t('preferences.showTabs')">
        <n-switch
          :value="current.show_tabs"
          :aria-label="t('preferences.showTabs')"
          @update:value="(show_tabs: boolean) => save({ show_tabs })"
        />
      </n-form-item>
      <n-form-item :label="t('preferences.tabCache')" :feedback="t('preferences.tabCacheHelp')">
        <n-switch
          :value="current.tab_cache"
          :aria-label="t('preferences.tabCache')"
          :disabled="!current.show_tabs"
          @update:value="(tab_cache: boolean) => save({ tab_cache })"
        />
      </n-form-item>

      <h3 class="preferences-card__group">{{ t('preferences.table') }}</h3>
      <n-form-item :label="t('preferences.rowRefresh')" :feedback="t('preferences.rowRefreshHelp')">
        <n-radio-group
          :value="current.row_refresh"
          size="small"
          :aria-label="t('preferences.rowRefresh')"
          @update:value="(row_refresh) => save({ row_refresh })"
        >
          <n-radio-button value="table">{{ t('preferences.rowRefreshTable') }}</n-radio-button>
          <n-radio-button value="row">{{ t('preferences.rowRefreshRow') }}</n-radio-button>
        </n-radio-group>
      </n-form-item>

      <h3 class="preferences-card__group">{{ t('preferences.language') }}</h3>
      <n-form-item :label="t('preferences.defaultLanguage')">
        <n-select
          class="preferences-card__select"
          size="small"
          :value="current.locale"
          :options="languageOptions"
          :aria-label="t('preferences.defaultLanguage')"
          @update:value="(locale: string) => save({ locale })"
        />
      </n-form-item>
    </n-form>
  </n-card>
</template>

<style scoped>
.preferences-card__intro {
  display: block;
  margin-bottom: 8px;
  font-size: 13px;
}
.preferences-card__form {
  max-width: 640px;
}
.preferences-card__group {
  margin: 16px 0 8px;
  font-size: 14px;
  font-weight: 600;
  color: var(--console-ink);
}
.preferences-card__colors {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.preferences-card__swatch {
  width: 24px;
  height: 24px;
  padding: 0;
  border: 2px solid transparent;
  border-radius: 6px;
  cursor: pointer;
  box-shadow: inset 0 0 0 2px var(--console-surface);
}
.preferences-card__swatch--active {
  border-color: var(--console-ink);
}
.preferences-card__picker {
  display: inline-block;
  width: 120px;
}
.preferences-card__layouts {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
}
.preferences-card__layout {
  display: grid;
  justify-items: center;
  gap: 6px;
  padding: 8px;
  border: 1px solid var(--console-line);
  border-radius: 8px;
  background: var(--console-surface);
  color: var(--console-ink);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
}
.preferences-card__layout--active {
  border-color: var(--console-blue);
  box-shadow: 0 0 0 1px var(--console-blue);
}
.preferences-card__select {
  width: 220px;
}
.layout-sketch {
  position: relative;
  display: block;
  width: 72px;
  height: 48px;
  border-radius: 4px;
  background: var(--console-soft);
  overflow: hidden;
}
.layout-sketch i {
  position: absolute;
  display: block;
}
.layout-sketch__top {
  inset: 0 0 auto 0;
  height: 10px;
  background: color-mix(in srgb, var(--console-blue) 35%, var(--console-soft));
}
.layout-sketch__side {
  top: 0;
  bottom: 0;
  left: 0;
  width: 18px;
  background: var(--console-blue);
}
.layout-sketch__body {
  inset: 16px 6px 6px 24px;
  border-radius: 2px;
  background: var(--console-surface);
}
.layout-sketch--top .layout-sketch__top {
  background: var(--console-blue);
}
.layout-sketch--top .layout-sketch__side {
  display: none;
}
.layout-sketch--top .layout-sketch__body {
  left: 6px;
}
.layout-sketch--mix .layout-sketch__top {
  background: var(--console-blue);
}
.layout-sketch--mix .layout-sketch__side {
  top: 10px;
  background: color-mix(in srgb, var(--console-blue) 35%, var(--console-soft));
}
</style>
