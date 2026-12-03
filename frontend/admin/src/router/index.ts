import { t } from '@/i18n';
import {
  createRouter,
  createWebHistory,
  isNavigationFailure,
  NavigationFailureType,
  type RouteLocationRaw,
  type RouteRecordRaw,
} from 'vue-router';
import { useAuthStore } from '@/stores/auth';
import type { PermissionCode } from '@/api/generated/permissions';
import { menuLeaves } from './menu';

const menuRoutes: RouteRecordRaw[] = menuLeaves().map((n) => ({
  path: n.path!,
  name: n.route_name!,
  component: n.component!,
  meta: { permissionCode: n.permission, tenantOnly: !!n.tenantOnly },
}));

const router = createRouter({
  history: createWebHistory(),
  routes: [
    {
      path: '/login',
      name: 'login',
      component: () => import('@/views/LoginView.vue'),
      meta: { public: true },
    },
    {
      path: '/',
      name: 'admin-root',
      redirect: { name: 'overview' },
      component: () => import('@/components/AdminLayout.vue'),
      meta: { requiresAuth: true },
      children: [
        ...menuRoutes,
        {
          path: 'rbac/profile',
          name: 'rbac-my-profile',
          component: () => import('@/views/rbac/MyProfileView.vue'),
          meta: { title: t('navigation.profile') },
        },
      ],
    },
    {
      path: '/:pathMatch(.*)*',
      name: 'admin-fallback',
      component: () => import('@/views/NotFoundView.vue'),
      meta: { requiresAuth: true },
    },
  ],
});

/** Duplicated navigation is fine after sign-in; any other failure is real. */
export async function replaceAfterLogin(to: RouteLocationRaw) {
  try {
    await router.replace(to);
  } catch (e: unknown) {
    if (!isNavigationFailure(e, NavigationFailureType.duplicated)) throw e;
  }
}

export function resolvePostLoginNavigation(): RouteLocationRaw {
  const redirect = router.currentRoute.value.query.redirect;
  return typeof redirect === 'string' && redirect.startsWith('/') && !redirect.startsWith('//')
    ? redirect
    : { name: 'overview' };
}

router.beforeEach(async (to) => {
  const auth = useAuthStore();
  const signedIn = await auth.ensureSession();
  if (to.meta.public) return signedIn && to.name === 'login' ? { name: 'overview' } : true;
  if (!signedIn) return { name: 'login', query: { redirect: to.fullPath } };
  if (auth.mustChangePassword && to.name !== 'rbac-my-profile') return { name: 'rbac-my-profile' };
  const code = to.meta.permissionCode as PermissionCode | undefined;
  if (code && !auth.can(code)) return { name: 'overview' };
  if (to.meta.tenantOnly && !auth.tenantId) return { name: 'overview' };
  return true;
});

export default router;
