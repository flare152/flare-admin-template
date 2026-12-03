<script setup lang="ts">
import { t, localizedText } from '@/i18n';
import { AddOutline, BookOutline, FolderOpenOutline } from '@vicons/ionicons5';
import type { DictionariesModel } from '@/viewmodels/system/useDictionaries';
defineProps<{ vm: DictionariesModel }>();
</script>
<template>
  <aside class="category-panel">
    <div class="category-heading">
      <span><n-icon :component="FolderOpenOutline" /> {{ t('dictionary.categories') }}</span
      ><n-button
        v-if="vm.canCreate"
        quaternary
        circle
        size="small"
        :aria-label="t('dictionary.createCategory')"
        @click="vm.editCategory()"
        ><n-icon :component="AddOutline"
      /></n-button>
    </div>
    <div class="category-mobile">
      <n-select
        :value="vm.category"
        :options="vm.filterOptions"
        :aria-label="t('dictionary.filterCategory')"
        @update:value="vm.filter"
      />
    </div>
    <nav class="category-list" :aria-label="t('dictionary.categories')">
      <button :class="{ active: vm.category === 'all' }" @click="vm.filter('all')">
        <span>{{ t('dictionary.all') }}</span
        ><n-icon :component="BookOutline" />
      </button>
      <button
        :class="{ active: vm.category === 'uncategorized' }"
        @click="vm.filter('uncategorized')"
      >
        <span>{{ t('dictionary.uncategorized') }}</span
        ><span>—</span>
      </button>
      <div class="category-divider">
        {{ t('dictionary.customCategories') }} <span>{{ vm.categories.length }}</span>
      </div>
      <button
        v-for="c in vm.categories"
        :key="c.id"
        :class="{ active: vm.category === c.id }"
        @click="vm.filter(c.id)"
      >
        <span>{{ localizedText(c.name, c.name_i18n) }}</span
        ><span class="category-count">{{ c.dictionary_count }}</span>
      </button>
      <p v-if="!vm.categories.length" class="category-hint">
        {{ vm.canCreate ? t('dictionary.categoryHelp') : t('dictionary.noCategories') }}
      </p>
    </nav>
    <div v-if="vm.selectedGroup" class="category-actions">
      <span class="mono">{{ vm.selectedGroup.code }}</span
      ><n-space
        ><n-button
          v-if="vm.canUpdate"
          text
          size="tiny"
          @click="vm.editCategory(vm.selectedGroup)"
          >{{ t('dictionary.editCategory') }}</n-button
        ><n-button
          v-if="vm.canDelete"
          text
          size="tiny"
          type="error"
          @click="vm.deleteCategory(vm.selectedGroup)"
          >{{ t('dictionary.deleteCategoryTitle') }}</n-button
        ></n-space
      >
    </div>
  </aside>
</template>
<style scoped src="@/components/dictionary/dictionary.css"></style>
