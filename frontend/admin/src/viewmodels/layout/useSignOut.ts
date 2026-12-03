import { useMessage } from 'naive-ui';
import { useRouter } from 'vue-router';
import { t } from '@/i18n';
import { revokeSession } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';

/** Ends the server session; the local session ends even when the server cannot be reached. */
export function useSignOut() {
  const auth = useAuthStore(),
    router = useRouter(),
    message = useMessage();
  return async function signOut() {
    try {
      await revokeSession();
    } catch {
      message.warning(t('auth.localSignOut'));
    } finally {
      auth.logout();
      await router.replace('/login');
    }
  };
}
