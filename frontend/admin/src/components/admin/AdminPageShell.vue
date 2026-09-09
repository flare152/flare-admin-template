<template>
  <div class="admin-page-shell">
    <header class="admin-page-shell__head">
      <div class="admin-page-shell__titles">
        <div class="admin-page-shell__title-row">
          <h1 class="admin-page-shell__title">{{ title }}</h1>
          <div v-if="$slots['title-extra']" class="admin-page-shell__title-extra">
            <slot name="title-extra" />
          </div>
        </div>
        <p v-if="description" class="admin-page-shell__desc">{{ description }}</p>
      </div>
      <div v-if="$slots.toolbar" class="admin-page-shell__toolbar">
        <slot name="toolbar" />
      </div>
    </header>
    <div v-if="$slots['before-table']" class="admin-page-shell__before">
      <slot name="before-table" />
    </div>
    <div class="admin-page-shell__body">
      <slot />
    </div>
  </div>
</template>

<script setup lang="ts">
defineProps<{
  title: string;
  description?: string;
}>();
</script>

<style scoped>
.admin-page-shell {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
  padding: 10px;
  box-sizing: border-box;
}
.admin-page-shell__head {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-bottom: 10px;
  flex-shrink: 0;
}
@media (min-width: 720px) {
  .admin-page-shell__head {
    flex-direction: row;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
}
.admin-page-shell__titles {
  min-width: 0;
}
.admin-page-shell__title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 10px;
}
.admin-page-shell__title-extra {
  flex-shrink: 0;
  font-size: 13px;
  font-weight: 500;
}
.admin-page-shell__title {
  margin: 0;
  font-size: 18px;
  font-weight: 700;
  color: var(--shell-title, #0f172a);
  letter-spacing: 0.02em;
  line-height: 1.3;
}
.admin-page-shell__desc {
  margin: 6px 0 0;
  font-size: 13px;
  line-height: 1.5;
  color: var(--shell-desc, #64748b);
  max-width: 720px;
  white-space: pre-line;
}
.admin-page-shell__toolbar {
  flex-shrink: 0;
  width: 100%;
}
@media (min-width: 720px) {
  .admin-page-shell__toolbar {
    width: auto;
    margin-left: auto;
  }
}
.admin-page-shell__before {
  margin-bottom: 8px;
  flex-shrink: 0;
}
.admin-page-shell__body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
</style>

<style>
/* 与列表页内联工具条配合（各业务页共用 class 名） */
.admin-toolbar-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
}
</style>
