<script setup lang="ts">
import { t, localizedText } from '@/i18n';
import DictionarySelect from '@/components/DictionarySelect.vue';
import type { DictionariesModel } from '@/viewmodels/system/useDictionaries';
defineProps<{ vm: DictionariesModel }>();
</script>
<template>
  <n-modal
    v-model:show="vm.previewShow"
    preset="card"
    :title="
      t('dictionary.previewTitle', {
        name: localizedText(vm.preview?.name ?? '', vm.preview?.name_i18n),
      })
    "
    style="width: min(440px, 94vw)"
  >
    <template v-if="vm.preview">
      <p
        v-if="vm.preview.description || Object.keys(vm.preview.description_i18n ?? {}).length"
        class="preview-description"
      >
        {{ localizedText(vm.preview.description, vm.preview.description_i18n) }}
      </p>
      <p class="preview-description">{{ t('dictionary.previewHelp') }}</p>
      <DictionarySelect
        v-if="vm.preview.is_active"
        :key="vm.previewVersion"
        v-model:value="vm.previewValue"
        :dictionary-code="vm.preview.code"
        :aria-label="
          localizedText(vm.preview.name, vm.preview.name_i18n) + t('dictionary.previewSelection')
        "
      />
      <n-alert v-else type="info">{{ t('dictionary.disabledHelp') }}</n-alert>
      <p class="preview-description">
        {{ t('dictionary.storedValuePrefix')
        }}<code>{{ vm.previewValue ?? t('dictionary.notSelected') }}</code>
      </p>
    </template>
  </n-modal>
</template>
<style scoped src="@/components/dictionary/dictionary.css"></style>
