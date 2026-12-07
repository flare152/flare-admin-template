<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch, type Component } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { NButton, NDropdown, NIcon, type DropdownOption } from 'naive-ui';
import {
  ChevronBackOutline,
  ChevronForwardOutline,
  CloseOutline,
  EllipsisHorizontalOutline,
  PinOutline,
  RefreshOutline,
} from '@vicons/ionicons5';
import { t } from '@/i18n';
import { useSavePreferences } from '@/viewmodels/layout/useSavePreferences';
import { useTabsStore } from '@/stores/tabs';
import { MAX_PINNED_TABS } from '@/utils/preferences';
import { closeTargets, move, nextActive, type CloseKind } from '@/utils/tabs';

const props = defineProps<{
  /** Title and icon of a route; `null` when the viewer cannot open it. */
  page: (name: string) => { title: string; icon: Component } | null;
}>();
const tabs = useTabsStore();
const savePreferences = useSavePreferences();
const route = useRoute();
const router = useRouter();

const names = computed(() => tabs.names((name) => !!props.page(name)));
const active = computed(() => String(route.name ?? ''));
const strip = ref<HTMLElement>();

function go(name: string) {
  if (name === active.value) return;
  tabs.markTabNavigation();
  void router.push(tabs.paths[name] ?? { name });
}
function close(kind: CloseKind, target: string) {
  const closing = closeTargets(kind, names.value, target, tabs.isFixed);
  if (!closing.length) return;
  const next = closing.includes(active.value)
    ? nextActive(names.value, closing, active.value, tabs.home)
    : null;
  tabs.close(closing);
  if (next) go(next);
}
const savePinned = (pinned: string[]) => savePreferences({ pinned_tabs: pinned });
function togglePin(name: string) {
  const pinned = tabs.pinned;
  if (pinned.includes(name)) {
    tabs.unpinned(name);
    savePinned(pinned.filter((n) => n !== name));
  } else savePinned([...pinned, name]);
}
/** Refreshing another tab opens it freshly; refreshing the current one mounts it again. */
function refresh(name: string) {
  if (name === active.value) void tabs.refresh(name);
  else void router.push(tabs.paths[name] ?? { name });
}

function options(target: string): DropdownOption[] {
  const pinned = tabs.pinned.includes(target);
  const none = (kind: CloseKind) => !closeTargets(kind, names.value, target, tabs.isFixed).length;
  return [
    { key: 'refresh', label: t('tabs.refresh') },
    {
      key: 'pin',
      label: t(pinned ? 'tabs.unpin' : 'tabs.pin'),
      disabled: target === tabs.home || (!pinned && tabs.pinned.length >= MAX_PINNED_TABS),
    },
    { type: 'divider', key: 'divider' },
    { key: 'self', label: t('tabs.close'), disabled: tabs.isFixed(target) },
    { key: 'others', label: t('tabs.closeOthers'), disabled: none('others') },
    { key: 'left', label: t('tabs.closeLeft'), disabled: none('left') },
    { key: 'right', label: t('tabs.closeRight'), disabled: none('right') },
    { key: 'all', label: t('tabs.closeAll'), disabled: none('all') },
  ];
}
function act(key: string, target: string) {
  menu.show = false;
  if (key === 'refresh') refresh(target);
  else if (key === 'pin') togglePin(target);
  else close(key as CloseKind, target);
}
const menu = reactive({ show: false, x: 0, y: 0, target: '' });
function openMenu(event: MouseEvent, target: string) {
  event.preventDefault();
  menu.show = false;
  void nextTick(() =>
    Object.assign(menu, { show: true, x: event.clientX, y: event.clientY, target }),
  );
}

// Pinned tabs reorder among themselves (saved to the account), other tabs among themselves.
const dragging = ref('');
const group = (name: string) =>
  name === tabs.home ? 'home' : tabs.isFixed(name) ? 'pinned' : 'open';
function dragStart(event: DragEvent, name: string) {
  if (name === tabs.home) return event.preventDefault();
  dragging.value = name;
  event.dataTransfer?.setData('text/plain', name);
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move';
}
function dragOver(event: DragEvent, name: string) {
  if (dragging.value && dragging.value !== name && group(dragging.value) === group(name))
    event.preventDefault();
}
function drop(name: string) {
  const from = dragging.value;
  dragging.value = '';
  if (!from || from === name || group(from) !== group(name)) return;
  if (group(name) === 'pinned') savePinned(move(tabs.pinned, from, name));
  else tabs.reorder(from, name);
}

function scroll(direction: number) {
  strip.value?.scrollBy({ left: direction * 240, behavior: 'smooth' });
}
watch(
  active,
  () =>
    void nextTick(() =>
      strip.value
        ?.querySelector('.tab-bar__tab--active')
        ?.scrollIntoView({ block: 'nearest', inline: 'nearest' }),
    ),
  { immediate: true },
);
</script>

<template>
  <div class="tab-bar">
    <n-button
      quaternary
      size="small"
      class="tab-bar__arrow"
      :aria-label="t('tabs.scrollLeft')"
      @click="scroll(-1)"
      ><n-icon :component="ChevronBackOutline"
    /></n-button>
    <div ref="strip" class="tab-bar__strip" role="tablist" :aria-label="t('tabs.label')">
      <div
        v-for="name in names"
        :key="name"
        role="tab"
        tabindex="0"
        class="tab-bar__tab"
        :class="{
          'tab-bar__tab--active': name === active,
          'tab-bar__tab--dragging': name === dragging,
        }"
        :aria-selected="name === active"
        :draggable="name !== tabs.home"
        @click="go(name)"
        @keydown.enter.prevent="go(name)"
        @keydown.space.prevent="go(name)"
        @auxclick.prevent="(e: MouseEvent) => e.button === 1 && close('self', name)"
        @contextmenu="(e: MouseEvent) => openMenu(e, name)"
        @dragstart="(e: DragEvent) => dragStart(e, name)"
        @dragover="(e: DragEvent) => dragOver(e, name)"
        @drop.prevent="drop(name)"
        @dragend="dragging = ''"
      >
        <n-icon :component="page(name)!.icon" class="tab-bar__icon" />
        <span class="tab-bar__title">{{ page(name)!.title }}</span>
        <n-icon
          v-if="tabs.pinned.includes(name)"
          :component="PinOutline"
          class="tab-bar__pin"
          :aria-label="t('tabs.pinned')"
        />
        <button
          v-else-if="!tabs.isFixed(name)"
          type="button"
          class="tab-bar__close"
          :aria-label="t('tabs.closeNamed', { name: page(name)!.title })"
          @click.stop="close('self', name)"
        >
          <n-icon :component="CloseOutline" />
        </button>
      </div>
    </div>
    <n-button
      quaternary
      size="small"
      class="tab-bar__arrow"
      :aria-label="t('tabs.scrollRight')"
      @click="scroll(1)"
      ><n-icon :component="ChevronForwardOutline"
    /></n-button>
    <n-button
      quaternary
      size="small"
      class="tab-bar__action"
      :aria-label="t('tabs.refresh')"
      :title="t('tabs.refresh')"
      @click="refresh(active)"
      ><n-icon :component="RefreshOutline"
    /></n-button>
    <n-dropdown
      trigger="click"
      :options="options(active)"
      @select="(key: string) => act(key, active)"
    >
      <n-button
        quaternary
        size="small"
        class="tab-bar__action"
        :aria-label="t('tabs.more')"
        :title="t('tabs.more')"
        ><n-icon :component="EllipsisHorizontalOutline"
      /></n-button>
    </n-dropdown>
    <n-dropdown
      trigger="manual"
      placement="bottom-start"
      :show="menu.show"
      :x="menu.x"
      :y="menu.y"
      :options="options(menu.target)"
      @select="(key: string) => act(key, menu.target)"
      @clickoutside="menu.show = false"
    />
  </div>
</template>

<style scoped>
.tab-bar {
  height: 40px;
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 0 6px;
  border-bottom: 1px solid var(--console-line);
  background: var(--console-surface);
}
.tab-bar__strip {
  flex: 1;
  min-width: 0;
  display: flex;
  gap: 6px;
  overflow-x: auto;
  scrollbar-width: none;
  padding: 0 2px;
}
.tab-bar__strip::-webkit-scrollbar {
  display: none;
}
.tab-bar__tab {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--console-line);
  border-radius: 6px;
  color: var(--console-ink);
  font-size: 13px;
  cursor: pointer;
  user-select: none;
  transition:
    background 0.15s,
    border-color 0.15s,
    color 0.15s;
}
.tab-bar__tab:hover {
  background: var(--console-soft);
}
.tab-bar__tab--active {
  color: var(--console-blue);
  border-color: color-mix(in srgb, var(--console-blue) 45%, transparent);
  background: color-mix(in srgb, var(--console-blue) 10%, transparent);
}
.tab-bar__tab--dragging {
  opacity: 0.5;
}
.tab-bar__icon,
.tab-bar__pin {
  font-size: 14px;
}
.tab-bar__pin {
  color: var(--console-muted);
}
.tab-bar__title {
  max-width: 160px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tab-bar__close {
  display: inline-grid;
  place-items: center;
  width: 16px;
  height: 16px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: none;
  color: inherit;
  cursor: pointer;
  font-size: 13px;
}
.tab-bar__close:hover {
  background: color-mix(in srgb, currentColor 15%, transparent);
}
@media (max-width: 600px) {
  .tab-bar__arrow {
    display: none;
  }
}
</style>
