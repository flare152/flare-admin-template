<template>
  <div class="list-page">
    <n-alert v-if="error" type="error" class="list-page__error" :bordered="false">{{
      error
    }}</n-alert>
    <section class="list-page__panel">
      <div
        v-if="hasSlot('search') || hasSlot('search-extra') || hasSlot('search-hint')"
        class="list-page__query"
        aria-label="查询条件"
      >
        <div v-if="hasSlot('search-hint')" class="list-page__search-hint">
          <slot name="search-hint" />
        </div>
        <div v-if="hasSlot('search') || hasSlot('search-extra')" class="list-page__search-main">
          <div class="list-page__search-grid">
            <slot name="search" /><slot v-if="searchExpanded" name="search-extra" />
          </div>
          <div class="list-page__search-actions">
            <n-button
              v-if="searchExpandable && hasSlot('search-extra')"
              text
              type="primary"
              @click="searchExpanded = !searchExpanded"
              >{{ searchExpanded ? '收起' : '展开'
              }}<n-icon :component="searchExpanded ? ChevronUpOutline : ChevronDownOutline"
            /></n-button>
            <slot name="search-actions"
              ><n-button type="primary" :loading="loading" @click="emit('search')">{{
                searchLabel
              }}</n-button
              ><n-button @click="emit('reset')">{{ resetLabel }}</n-button></slot
            >
          </div>
        </div>
      </div>
      <div
        v-if="hasSlot('actions') || hasSlot('actions-extra')"
        class="list-page__actions"
        role="group"
        aria-label="列表操作"
      >
        <div v-if="hasSlot('actions')" class="list-page__actions-left"><slot name="actions" /></div>
        <div v-if="hasSlot('actions-extra')" class="list-page__actions-right">
          <slot name="actions-extra" />
        </div>
      </div>
      <div ref="bodyRef" class="list-page__table-body">
        <n-spin :show="loading"><slot name="table" :max-height="tableMaxHeight" /></n-spin>
      </div>
      <footer v-if="hasSlot('pagination')" class="list-page__pagination" aria-label="分页">
        <slot name="pagination" />
      </footer>
    </section>
  </div>
</template>
<script setup lang="ts">
import { Comment, Fragment, Text, onMounted, onUnmounted, ref, useSlots, type VNode } from 'vue';
import type { RouteLocationRaw } from 'vue-router';
import { NButton, NAlert, NIcon, NSpin } from 'naive-ui';
import { ChevronDownOutline, ChevronUpOutline } from '@vicons/ionicons5';
export type ListPageBreadcrumb = { label: string; to?: RouteLocationRaw };
const props = withDefaults(
  defineProps<{
    /** Navigation belongs to AdminLayout; retained for source compatibility. */
    breadcrumbs?: ListPageBreadcrumb[];
    loading?: boolean;
    error?: string;
    searchExpandable?: boolean;
    defaultSearchExpanded?: boolean;
    searchLabel?: string;
    resetLabel?: string;
    tableMinHeight?: number;
  }>(),
  {
    loading: false,
    error: '',
    searchExpandable: true,
    defaultSearchExpanded: false,
    searchLabel: '查询',
    resetLabel: '重置',
  },
);
const emit = defineEmits<{ search: []; reset: [] }>();
const slots = useSlots(),
  bodyRef = ref<HTMLElement | null>(null),
  tableMaxHeight = ref(0),
  searchExpanded = ref(props.defaultSearchExpanded);
// Called during render so v-if permissions remain reactive. Empty fragments/comments do not create an action bar.
function visible(nodes: VNode[]): boolean {
  return nodes.some((node) => {
    if (node.type === Comment) return false;
    if (node.type === Text) return String(node.children ?? '').trim().length > 0;
    if (node.type === Fragment)
      return Array.isArray(node.children) && visible(node.children as VNode[]);
    return true;
  });
}
function hasSlot(name: string) {
  return visible(slots[name]?.() ?? []);
}
let observer: ResizeObserver | undefined;
onMounted(() => {
  observer = new ResizeObserver(() => {
    const body = bodyRef.value;
    if (body)
      tableMaxHeight.value = Math.max(
        0,
        body.clientHeight - (body.querySelector('thead')?.getBoundingClientRect().height ?? 48),
      );
  });
  if (bodyRef.value) observer.observe(bodyRef.value);
});
onUnmounted(() => observer?.disconnect());
</script>
<style scoped>
.list-page {
  height: 100%;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow: hidden;
}
.list-page__error {
  flex-shrink: 0;
}
.list-page__panel {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--console-line, #e3e9f2);
  border-radius: 10px;
  background: var(--console-surface, #fff);
  overflow: hidden;
}
.list-page__query {
  flex-shrink: 0;
  padding: 18px 20px;
  border-bottom: 1px solid var(--console-line, #e3e9f2);
}
.list-page__search-hint {
  margin-bottom: 14px;
  color: var(--console-muted, #6b7c93);
  font-size: 13px;
}
.list-page__search-main {
  display: flex;
  align-items: flex-end;
  flex-wrap: wrap;
  gap: 14px 20px;
}
.list-page__search-grid {
  display: flex;
  align-items: flex-end;
  flex-wrap: wrap;
  gap: 12px 18px;
  min-width: 0;
}
.list-page__search-grid :deep(> *) {
  width: 260px;
  max-width: 100%;
}
.list-page__search-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.list-page__actions {
  flex-shrink: 0;
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  padding: 12px 20px;
  border-bottom: 1px solid var(--console-line, #e3e9f2);
}
.list-page__actions-left,
.list-page__actions-right {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.list-page__actions-right {
  margin-left: auto;
}
.list-page__table-body {
  flex: 1;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
}
.list-page__table-body :deep(.n-spin-container),
.list-page__table-body :deep(.n-spin-content),
.list-page__table-body :deep(.n-data-table) {
  height: 100%;
  min-height: 0;
}
.list-page__pagination {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
  padding: 14px 20px;
  border-top: 1px solid var(--console-line, #e3e9f2);
}
@media (max-width: 720px) {
  .list-page__query {
    max-height: 50%;
    overflow-y: auto;
    padding: 12px;
  }
  .list-page__search-grid {
    width: 100%;
  }
  .list-page__search-grid :deep(> *) {
    width: 100%;
  }
  .list-page__actions {
    padding: 10px 12px;
  }
  .list-page__pagination {
    padding: 12px;
  }
}
</style>
