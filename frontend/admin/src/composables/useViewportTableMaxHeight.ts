import { onMounted, onUnmounted, ref, type Ref } from 'vue';

/**
 * 管理端 DataTable 纵向滚动高度：避免 flex-height 在嵌套 flex 下表体高度为 0 导致「有数据不显示」。
 */
export function useViewportTableMaxHeight(offsetPx = 300, minPx = 240): Ref<number> {
  const maxHeight = ref(minPx);
  function sync() {
    maxHeight.value = Math.max(minPx, window.innerHeight - offsetPx);
  }
  onMounted(() => {
    sync();
    window.addEventListener('resize', sync);
  });
  onUnmounted(() => {
    window.removeEventListener('resize', sync);
  });
  return maxHeight;
}
