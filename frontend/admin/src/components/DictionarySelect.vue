<script setup lang="ts">
import { t } from '@/i18n';

import { NSelect, NButton } from 'naive-ui';
import { useDictionary } from '@/composables/useDictionary';
defineOptions({ inheritAttrs: false });
const props = withDefaults(
  defineProps<{
    dictionaryCode: string;
    value?: string | string[] | null;
    multiple?: boolean;
    disabled?: boolean;
    placeholder?: string;
    clearable?: boolean;
  }>(),
  { value: null, multiple: false, disabled: false, placeholder: '', clearable: true },
);
const emit = defineEmits<{ 'update:value': [value: string | string[] | null] }>();
const { options, loading, error, reload } = useDictionary(() => props.dictionaryCode);
defineExpose({ reload });
</script>
<template>
  <div class="dictionary-select">
    <n-select
      v-bind="$attrs"
      :value="value"
      :options="options"
      :loading="loading"
      :multiple="multiple"
      :disabled="disabled || !dictionaryCode || loading || !!error"
      :placeholder="placeholder || t('请选择')"
      :clearable="clearable"
      filterable
      :status="error ? 'error' : undefined"
      @update:value="(v: string | string[] | null) => emit('update:value', v)"
    >
      <template #empty>{{ t('暂无可选项，请检查字典是否启用。') }}</template>
    </n-select>
    <div v-if="error" role="alert" class="dictionary-select-error">
      {{ error }}
      <n-button text type="primary" size="tiny" @click="reload">{{ t('重试') }}</n-button>
    </div>
  </div>
</template>
<style scoped>
.dictionary-select {
  min-width: 0;
  width: 100%;
}
.dictionary-select-error {
  margin-top: 6px;
  font-size: 12px;
  color: #d03050;
}
</style>
