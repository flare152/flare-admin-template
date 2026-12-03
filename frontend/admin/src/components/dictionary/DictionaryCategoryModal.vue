<script setup lang="ts">
import { t } from '@/i18n';
import TranslationFields from '@/components/TranslationFields.vue';
import type { DictionariesModel } from '@/viewmodels/system/useDictionaries';
defineProps<{ vm: DictionariesModel }>();
</script>
<template>
  <n-modal
    v-model:show="vm.categoryShow"
    preset="card"
    :title="vm.categoryEditing ? t('dictionary.editCategory') : t('dictionary.createCategory')"
    style="width: min(460px, 94vw)"
    :mask-closable="!vm.categorySaving"
  >
    <n-form label-placement="top" :disabled="vm.categorySaving"
      ><n-form-item :label="t('dictionary.categoryName')" required
        ><n-input
          v-model:value="vm.categoryForm.name"
          maxlength="128"
          :placeholder="t('dictionary.categoryNamePlaceholder')" /></n-form-item
      ><TranslationFields
        v-model:value="vm.categoryForm.name_i18n"
        :label="t('dictionary.categoryTranslations')"
        :disabled="vm.categorySaving" /><n-form-item :label="t('dictionary.categoryCode')" required
        ><n-input
          v-model:value="vm.categoryForm.code"
          maxlength="64"
          :placeholder="t('dictionary.categoryCodePlaceholder')" /></n-form-item
      ><n-form-item :label="t('common.sortOrder')"
        ><n-input-number
          :value="vm.categoryForm.sort_order"
          :min="-2147483648"
          :max="2147483647"
          :precision="0"
          @update:value="
            (v: number | null) => (vm.categoryForm.sort_order = v ?? 0)
          " /></n-form-item></n-form
    ><template #footer
      ><n-space justify="end"
        ><n-button :disabled="vm.categorySaving" @click="vm.categoryShow = false">{{
          t('common.cancel')
        }}</n-button
        ><n-button type="primary" :loading="vm.categorySaving" @click="vm.saveCategory">{{
          t('dictionary.saveCategory')
        }}</n-button></n-space
      ></template
    >
  </n-modal>
</template>
