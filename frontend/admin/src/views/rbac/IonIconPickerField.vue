<template>
  <div class="ion-icon-picker">
    <n-input-group>
      <n-input
        :value="modelValue"
        clearable
        :placeholder="t('iconPicker.placeholder')"
        @update:value="onInputUpdate"
      >
        <template #prefix>
          <n-icon :size="18" :component="previewIcon" class="ion-icon-picker__preview" />
        </template>
      </n-input>
      <n-popover
        v-model:show="pickerOpen"
        trigger="click"
        placement="bottom-end"
        :show-arrow="false"
        style="padding: 0"
      >
        <template #trigger>
          <n-button type="primary" ghost class="ion-icon-picker__trigger">
            <n-icon :component="AppsOutline" :size="18" />
            <span class="ion-icon-picker__trigger-text">{{ t('iconPicker.select') }}</span>
          </n-button>
        </template>
        <div class="ion-icon-picker__panel">
          <n-input
            v-model:value="filterText"
            clearable
            size="small"
            :placeholder="t('iconPicker.searchPlaceholder')"
            class="ion-icon-picker__filter"
          >
            <template #prefix>
              <n-icon :component="SearchOutline" />
            </template>
          </n-input>
          <n-text v-if="filteredCatalog.length === 0" depth="3" class="ion-icon-picker__empty">
            {{ t('iconPicker.empty') }}
          </n-text>
          <!-- 原生滚动：Naive NScrollbar 的 max-height 常无法约束内部轨道，导致一次露出过多行 -->
          <div v-else class="ion-icon-picker__scroll">
            <div class="ion-icon-picker__grid">
              <button
                v-for="item in filteredCatalog"
                :key="item.value"
                type="button"
                class="ion-icon-picker__cell"
                :class="{
                  'ion-icon-picker__cell--active':
                    item.value === (modelValue || '').trim().toLowerCase(),
                }"
                :title="`${translateKey('icon.' + item.value)} (${item.value})`"
                @click="selectItem(item.value)"
              >
                <n-icon :size="22" :component="item.component" />
                <span class="ion-icon-picker__cell-label">{{
                  translateKey('icon.' + item.value)
                }}</span>
              </button>
            </div>
          </div>
        </div>
      </n-popover>
    </n-input-group>
    <n-text v-if="modelValue?.trim()" depth="3" class="ion-icon-picker__hint">
      {{ t('iconPicker.selectedPrefix')
      }}<n-text tag="code" depth="2">{{ modelValue.trim() }}</n-text>
    </n-text>
  </div>
</template>

<script setup lang="ts">
import { t, translateKey } from '@/i18n';

import { computed, ref, watch } from 'vue';
import { NButton, NIcon, NInput, NInputGroup, NPopover, NText } from 'naive-ui';
import { AppsOutline, SearchOutline } from '@vicons/ionicons5';
import { MENU_ICON_CATALOG } from '@/utils/ioniconsMenuCatalog';
import { menuIconComponent } from '@/utils/menuIcons';

const modelValue = defineModel<string>({ default: '' });

const pickerOpen = ref(false);
const filterText = ref('');

const previewIcon = computed(() => menuIconComponent(modelValue.value));

const filteredCatalog = computed(() => {
  const q = filterText.value.trim().toLowerCase();
  if (!q) return MENU_ICON_CATALOG;
  return MENU_ICON_CATALOG.filter((item) => {
    if (item.value.includes(q)) return true;
    if (item.label.toLowerCase().includes(q)) return true;
    if (item.keywords?.some((k) => k.toLowerCase().includes(q))) return true;
    return false;
  });
});

watch(pickerOpen, (open) => {
  if (open) filterText.value = '';
});

function selectItem(value: string) {
  modelValue.value = value;
  pickerOpen.value = false;
}

function onInputUpdate(v: string | null) {
  modelValue.value = v ?? '';
}
</script>

<style scoped>
.ion-icon-picker {
  width: 100%;
}
.ion-icon-picker__preview {
  color: var(--n-text-color-2);
}
.ion-icon-picker__trigger {
  padding-left: 10px;
  padding-right: 12px;
}
.ion-icon-picker__trigger-text {
  margin-left: 6px;
}
.ion-icon-picker__panel {
  width: min(400px, calc(100vw - 48px));
  padding: 10px;
  box-sizing: border-box;
}
.ion-icon-picker__filter {
  margin-bottom: 8px;
}
.ion-icon-picker__empty {
  display: block;
  padding: 16px 8px;
  text-align: center;
  font-size: 13px;
}
/*
 * 4 列网格：可视区域固定约 4 行（含行间 gap），其余 overflow 滚动。
 * 行高 = 单元 min-height + 行间距；gap 6px → 4 行有 3 道竖向缝。
 */
.ion-icon-picker__scroll {
  --ion-row: 56px;
  --ion-gap: 6px;
  max-height: calc(4 * var(--ion-row) + 3 * var(--ion-gap));
  overflow-y: auto;
  overflow-x: hidden;
  overscroll-behavior: contain;
  padding-right: 2px;
  scrollbar-gutter: stable;
}
.ion-icon-picker__grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--ion-gap);
  align-content: start;
}
.ion-icon-picker__cell {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  min-height: var(--ion-row);
  box-sizing: border-box;
  padding: 5px 3px 4px;
  border: 1px solid var(--n-border-color);
  border-radius: 8px;
  background: var(--n-color);
  cursor: pointer;
  color: var(--n-text-color);
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
}
.ion-icon-picker__cell:hover {
  border-color: var(--n-primary-color);
  background: color-mix(in srgb, var(--n-primary-color) 12%, transparent);
}
.ion-icon-picker__cell--active {
  border-color: var(--n-primary-color);
  background: color-mix(in srgb, var(--n-primary-color) 18%, transparent);
}
.ion-icon-picker__cell-label {
  font-size: 11px;
  line-height: 1.2;
  text-align: center;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ion-icon-picker__hint {
  display: block;
  margin-top: 6px;
  font-size: 12px;
}
</style>
