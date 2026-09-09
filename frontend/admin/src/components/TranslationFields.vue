<script setup lang="ts">
import { computed } from 'vue';
import { NCollapse, NCollapseItem, NFormItem, NInput } from 'naive-ui';
import { languages, t, type Translations } from '@/i18n';
const props = withDefaults(
  defineProps<{
    value?: Translations | null;
    maxLength?: number;
    disabled?: boolean;
    label?: string;
    multiline?: boolean;
  }>(),
  { maxLength: 128, disabled: false, multiline: false },
);
const emit = defineEmits<{ 'update:value': [value: Translations] }>();
const locales = computed(() => [
  ...new Set([...Object.keys(languages), ...Object.keys(props.value ?? {})]),
]);
function update(locale: string, value: string) {
  const next = { ...props.value };
  if (value.trim()) next[locale] = value;
  else delete next[locale];
  emit('update:value', next);
}
</script>
<template>
  <n-collapse class="translation-fields">
    <n-collapse-item :title="label || t('i18n.translations')" name="translations">
      <n-form-item
        v-for="language in locales"
        :key="language"
        :label="languages[language as keyof typeof languages]?.label || language"
        :show-feedback="false"
      >
        <n-input
          :value="value?.[language] || ''"
          :maxlength="maxLength"
          :disabled="disabled"
          :aria-label="label ? label + ' · ' + language : language"
          :type="multiline ? 'textarea' : 'text'"
          :autosize="multiline ? { minRows: 2, maxRows: 4 } : undefined"
          :placeholder="t('i18n.defaultFallback')"
          @update:value="update(language, $event)"
        />
      </n-form-item>
    </n-collapse-item>
  </n-collapse>
</template>
<style scoped>
.translation-fields {
  margin-top: 8px;
  width: 100%;
}
.translation-fields :deep(.n-form-item) {
  margin-bottom: 8px;
}
</style>
