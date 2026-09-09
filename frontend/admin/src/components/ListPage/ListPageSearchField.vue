<template>
  <div class="list-page-search-field">
    <label v-if="label" class="list-page-search-field__label">{{ label }}</label>
    <div class="list-page-search-field__control">
      <slot />
    </div>
  </div>
</template>

<script setup lang="ts">
defineProps<{
  label?: string;
}>();
</script>

<style scoped>
.list-page-search-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}
.list-page-search-field__label {
  font-size: 13px;
  color: #64748b;
  line-height: 1.2;
}
.list-page-search-field__control {
  min-width: 0;
}
.list-page-search-field__control :deep(.n-input),
.list-page-search-field__control :deep(.n-select) {
  width: 100%;
}
</style>
