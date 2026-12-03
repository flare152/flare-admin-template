import { computed, ref } from 'vue';
import { errorMessage } from '@/api/errors';
import { fetchMyNotices, type MyNotice } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';
import { menuLeaves, visibleMenu } from '@/router/menu';

export const noticeAlertType = (level: MyNotice['level']) =>
  level === 'critical' ? 'error' : level === 'warning' ? 'warning' : 'info';

/** The signed-in staff member's notices and the pages they may open. */
export function useOverview() {
  const auth = useAuthStore(),
    notices = ref<MyNotice[]>([]),
    error = ref(''),
    loading = ref(false);
  const links = computed(() =>
    menuLeaves(visibleMenu(auth.can, !!auth.tenantId)).filter((n) => n.route_name !== 'overview'),
  );
  async function load() {
    loading.value = true;
    error.value = '';
    try {
      notices.value = await fetchMyNotices();
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }
  return { auth, notices, error, loading, links, load };
}
