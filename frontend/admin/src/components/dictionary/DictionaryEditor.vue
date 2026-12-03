<script setup lang="ts">
import { t } from '@/i18n';
import TranslationFields from '@/components/TranslationFields.vue';
import { DICTIONARY_ITEM_LIMIT, type DictionariesModel } from '@/viewmodels/system/useDictionaries';
defineProps<{ vm: DictionariesModel }>();
</script>
<template>
  <n-drawer v-model:show="vm.show" width="min(760px, 100vw)" :mask-closable="!vm.saving">
    <n-drawer-content
      :title="vm.editing ? t('dictionary.details') : t('dictionary.create')"
      closable
    >
      <n-form label-placement="top" :disabled="!vm.canEdit || vm.saving">
        <n-grid cols="1 540:2" :x-gap="18"
          ><n-form-item-gi :label="t('dictionary.name')" required
            ><n-input
              v-model:value="vm.form.name"
              maxlength="128"
              :placeholder="t('dictionary.namePlaceholder')" /></n-form-item-gi
          ><n-form-item-gi :label="t('dictionary.code')" required
            ><n-input
              v-model:value="vm.form.code"
              :placeholder="t('dictionary.codePlaceholder')"
              maxlength="64" /></n-form-item-gi
        ></n-grid>
        <TranslationFields
          v-model:value="vm.form.name_i18n"
          :label="t('dictionary.nameTranslations')"
          :disabled="!vm.canEdit || vm.saving"
        />
        <n-form-item :label="t('dictionary.categoryLabel')"
          ><n-select
            v-model:value="vm.form.category_id"
            :options="vm.categoryOptions"
            clearable
            filterable
            :placeholder="t('dictionary.uncategorized')"
        /></n-form-item>
        <n-form-item :label="t('dictionary.description')"
          ><n-input
            v-model:value="vm.form.description"
            type="textarea"
            maxlength="1000"
            :autosize="{ minRows: 2, maxRows: 4 }"
            :placeholder="t('dictionary.descriptionPlaceholder')"
        /></n-form-item>
        <TranslationFields
          v-model:value="vm.form.description_i18n"
          :label="t('dictionary.descriptionTranslations')"
          :max-length="1000"
          multiline
          :disabled="!vm.canEdit || vm.saving"
        />
        <n-form-item :label="t('dictionary.enable')"
          ><n-switch v-model:value="vm.form.is_active"
        /></n-form-item>
        <n-divider>{{
          t('dictionary.optionsCount', {
            count: vm.form.items.length,
            limit: DICTIONARY_ITEM_LIMIT,
          })
        }}</n-divider>
        <p class="item-help">
          {{ t('dictionary.optionsHelp') }}
        </p>
        <div class="dictionary-item-scroll">
          <div class="dictionary-item-head">
            <span>{{ t('dictionary.displayLabel') }}</span
            ><span>{{ t('dictionary.storedValue') }}</span
            ><span>{{ t('common.sortOrder') }}</span
            ><span>{{ t('common.enabled') }}</span
            ><span></span>
          </div>
          <div v-for="(item, index) in vm.form.items" :key="index" class="dictionary-item-row">
            <div>
              <n-input
                v-model:value="item.label"
                :placeholder="t('dictionary.labelPlaceholder')"
                maxlength="128"
                :aria-label="t('dictionary.label')"
              /><TranslationFields
                v-model:value="item.label_i18n"
                :label="t('dictionary.optionTranslations')"
                :disabled="!vm.canEdit || vm.saving"
              />
            </div>
            <n-input
              v-model:value="item.value"
              :placeholder="t('dictionary.valuePlaceholder')"
              maxlength="128"
              :aria-label="t('dictionary.value')"
            /><n-input-number
              :value="item.sort_order"
              :min="-2147483648"
              :max="2147483647"
              :precision="0"
              :show-button="false"
              :aria-label="t('common.sortOrder')"
              @update:value="(v: number | null) => (item.sort_order = v ?? 0)"
            /><n-switch v-model:value="item.is_active" :aria-label="t('common.enabled')" /><n-button
              quaternary
              :disabled="!vm.canEdit || vm.saving"
              :aria-label="t('dictionary.removeOption')"
              @click="vm.form.items.splice(index, 1)"
              >×</n-button
            >
          </div>
        </div>
        <n-button
          v-if="vm.canEdit"
          dashed
          block
          :disabled="vm.saving || vm.form.items.length >= DICTIONARY_ITEM_LIMIT"
          @click="vm.addItem()"
          >{{ t('dictionary.addOption') }}</n-button
        >
      </n-form>
      <template #footer
        ><n-space
          ><n-button :disabled="vm.saving" @click="vm.show = false">{{
            t('common.cancel')
          }}</n-button
          ><n-button v-if="vm.canEdit" type="primary" :loading="vm.saving" @click="vm.save">{{
            t('dictionary.save')
          }}</n-button></n-space
        ></template
      >
    </n-drawer-content>
  </n-drawer>
</template>
<style scoped src="@/components/dictionary/dictionary.css"></style>
