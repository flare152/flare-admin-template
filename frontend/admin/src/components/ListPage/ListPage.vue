<template>
  <div class="list-page">
    <header v-if="breadcrumbs.length" class="list-page__breadcrumb">
      <n-breadcrumb>
        <n-breadcrumb-item
          v-for="(item, index) in breadcrumbs"
          :key="`${item.label}-${index}`"
          :clickable="!!item.to"
          @click="onBreadcrumbClick(item)"
        >
          {{ item.label }}
        </n-breadcrumb-item>
      </n-breadcrumb>
    </header>

    <n-alert v-if="error" type="error" class="list-page__error" :bordered="false">{{
      error
    }}</n-alert>

    <section ref="tableWrapRef" class="list-page__panel">
      <div v-if="hasSearch || hasActions" class="list-page__toolbar">
        <div v-if="slots['search-hint']" class="list-page__search-hint">
          <slot name="search-hint" />
        </div>
        <div v-if="hasSearchFields" class="list-page__search-main">
          <div class="list-page__search-grid">
            <slot name="search" />
            <template v-if="searchExpanded">
              <slot name="search-extra" />
            </template>
          </div>
          <div class="list-page__search-actions">
            <n-button
              v-if="showExpandToggle"
              text
              type="primary"
              size="small"
              class="list-page__expand-btn"
              @click="toggleSearchExpanded"
            >
              {{ searchExpanded ? '收起' : '展开' }}
              <n-icon :component="searchExpanded ? ChevronUpOutline : ChevronDownOutline" />
            </n-button>
            <slot name="search-actions">
              <n-button type="primary" size="small" :loading="loading" @click="emit('search')">{{
                searchLabel
              }}</n-button>
              <n-button size="small" @click="emit('reset')">{{ resetLabel }}</n-button>
            </slot>
          </div>
        </div>

        <div
          v-if="hasActions"
          class="list-page__actions"
          :class="{ 'list-page__actions--with-search': hasSearchFields || slots['search-hint'] }"
        >
          <div class="list-page__actions-left">
            <slot name="actions" />
          </div>
          <div v-if="slots['actions-extra']" class="list-page__actions-right">
            <slot name="actions-extra" />
          </div>
        </div>
      </div>

      <div class="list-page__table-body">
        <n-spin :show="loading">
          <slot name="table" :max-height="tableMaxHeight" />
        </n-spin>
      </div>
      <footer v-if="slots.pagination" class="list-page__pagination">
        <slot name="pagination" />
      </footer>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useSlots } from 'vue';
import { useRouter, type RouteLocationRaw } from 'vue-router';
import { NBreadcrumb, NBreadcrumbItem, NButton, NAlert, NIcon, NSpin } from 'naive-ui';
import { ChevronDownOutline, ChevronUpOutline } from '@vicons/ionicons5';

export type ListPageBreadcrumb = {
  label: string;
  to?: RouteLocationRaw;
};

const props = withDefaults(
  defineProps<{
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
    breadcrumbs: () => [],
    loading: false,
    error: '',
    searchExpandable: true,
    defaultSearchExpanded: false,
    searchLabel: '查询',
    resetLabel: '重置',
    tableMinHeight: 240,
  },
);

const emit = defineEmits<{
  search: [];
  reset: [];
}>();

const slots = useSlots();
const router = useRouter();
const tableWrapRef = ref<HTMLElement | null>(null);
const tableMaxHeight = ref(props.tableMinHeight);
const searchExpanded = ref(props.defaultSearchExpanded);

const hasSearchFields = computed(() => !!(slots.search || slots['search-extra']));
const hasSearch = computed(() => !!(hasSearchFields.value || slots['search-hint']));
const hasActions = computed(() => !!(slots.actions || slots['actions-extra']));
const hasSearchExtra = computed(() => !!slots['search-extra']);
const showExpandToggle = computed(() => props.searchExpandable && hasSearchExtra.value);

let resizeObserver: ResizeObserver | null = null;

function toggleSearchExpanded() {
  searchExpanded.value = !searchExpanded.value;
  queueMicrotask(syncTableHeight);
}

function onBreadcrumbClick(item: ListPageBreadcrumb) {
  if (!item.to) return;
  void router.push(item.to);
}

function syncTableHeight() {
  const wrap = tableWrapRef.value;
  if (!wrap) return;
  const body = wrap.querySelector('.list-page__table-body') as HTMLElement | null;
  if (!body) return;
  tableMaxHeight.value = Math.max(props.tableMinHeight, body.clientHeight);
}

onMounted(() => {
  syncTableHeight();
  if (typeof ResizeObserver !== 'undefined' && tableWrapRef.value) {
    resizeObserver = new ResizeObserver(() => syncTableHeight());
    resizeObserver.observe(tableWrapRef.value);
  }
  window.addEventListener('resize', syncTableHeight);
});

onUnmounted(() => {
  resizeObserver?.disconnect();
  window.removeEventListener('resize', syncTableHeight);
});
</script>

<style scoped>
.list-page {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px 20px;
  box-sizing: border-box;
  overflow: hidden;
}

.list-page__breadcrumb {
  flex-shrink: 0;
}

.list-page__toolbar {
  flex-shrink: 0;
  padding: 12px 16px 4px;
  background: var(--console-soft, #fafbfc);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.list-page__search-hint {
  font-size: 13px;
  line-height: 1.5;
  color: var(--console-muted, #64748b);
}

.list-page__search-main {
  display: flex;
  align-items: flex-start;
  gap: 16px;
}

.list-page__search-grid {
  flex: 1;
  min-width: 0;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px 16px;
}

@media (max-width: 1100px) {
  .list-page__search-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 720px) {
  .list-page__search-main {
    flex-direction: column;
  }
  .list-page__search-grid {
    grid-template-columns: 1fr;
  }
  .list-page__search-actions {
    width: 100%;
    justify-content: flex-end;
  }
}

.list-page__search-actions {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding-top: 22px;
}

.list-page__expand-btn :deep(.n-icon) {
  margin-left: 2px;
}

.list-page__actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding-bottom: 2px;
}

.list-page__actions--with-search {
  padding-top: 8px;
  border-top: 1px solid var(--console-line, #e6eaf0);
}

.list-page__actions-left,
.list-page__actions-right {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.list-page__actions-left :deep(.n-button),
.list-page__actions-right :deep(.n-button) {
  height: 28px;
  padding: 0 12px;
  font-size: 13px;
}

.list-page__error {
  flex-shrink: 0;
}

.list-page__panel {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--console-line, #e6eaf0);
  border-radius: 12px;
  background: var(--console-surface, #ffffff);
  overflow: hidden;
}

.list-page__table-body {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  padding: 0 12px;
}

.list-page__table-body :deep(.n-data-table) {
  width: 100%;
}

.list-page__pagination {
  flex-shrink: 0;
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--console-line, #e6eaf0);
  background: var(--console-surface, #ffffff);
}
</style>
