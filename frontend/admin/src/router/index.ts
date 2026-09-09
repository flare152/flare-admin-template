import { t } from '@/i18n';
import {
  createRouter,
  createWebHistory,
  isNavigationFailure,
  NavigationFailureType,
  type RouteLocationRaw,
} from 'vue-router';
import { useAuthStore } from '@/stores/auth';
import type { AdminMenuNode } from '@/api/admin';

const viewModules = import.meta.glob('/src/views/**/*.vue');
const dynamicRouteNames = new Set<string>();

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
      component: () => import('@/components/AdminLayout.vue'),
      meta: { requiresAuth: true },
      children: [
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

function normalizeComponentPath(componentPath: string): string {
  if (componentPath.startsWith('/src/')) return componentPath;
  const p = componentPath.replace(/^\/+/, '');
  return `/src/${p}`;
}

function walkMenus(nodes: AdminMenuNode[], cb: (n: AdminMenuNode) => void) {
  for (const n of nodes) {
    cb(n);
    if (Array.isArray(n.children) && n.children.length > 0) {
      walkMenus(n.children, cb);
    }
  }
}

/** 当前导航菜单里是否包含该权限码（与后端已下发的菜单一致即可放行，避免仅因扁平码列表不同步挡路由）。 */
function menuHasPermissionKey(nodes: AdminMenuNode[], key: string): boolean {
  const k = key.trim();
  if (!k) return false;
  let found = false;
  walkMenus(nodes, (n) => {
    if (n.key === k) found = true;
  });
  return found;
}

/** 按 `route_name` 取菜单上的绝对路径（如 `/dashboard`）。 */
function menuFullPathForRouteName(nodes: AdminMenuNode[], routeName: string): string | null {
  const t = routeName.trim();
  if (!t) return null;
  let path: string | null = null;
  walkMenus(nodes, (n) => {
    if (path) return;
    if (n.route_name?.trim() !== t) return;
    const p = n.route_path?.trim();
    if (!p) return;
    path = p.startsWith('/') ? p : `/${p}`;
  });
  return path;
}

export function resetDynamicAdminRoutes() {
  for (const name of dynamicRouteNames) router.removeRoute(name);
  dynamicRouteNames.clear();
  lastMenuSignature = '';
}
let lastMenuSignature = '';
export function syncDynamicAdminRoutes(menuTree: AdminMenuNode[]) {
  const signature = JSON.stringify(menuTree);
  if (signature === lastMenuSignature) return;
  resetDynamicAdminRoutes();
  lastMenuSignature = signature;
  walkMenus(menuTree, (n) => {
    const routeName = n.route_name?.trim();
    const routePath = n.route_path?.trim();
    const componentPath = n.component_path?.trim();
    if (!routeName || !routePath || !componentPath) return;
    if (dynamicRouteNames.has(routeName)) return;
    const importer = viewModules[normalizeComponentPath(componentPath)];
    if (!importer) return;
    router.addRoute('admin-root', {
      path: routePath === '/' ? '' : routePath.replace(/^\/+/, ''),
      name: routeName,
      component: importer,
      meta: { permissionCode: n.key },
    });
    dynamicRouteNames.add(routeName);
  });
}

function routeMetaForName(name: string | symbol | undefined | null) {
  if (!name || typeof name !== 'string') return undefined;
  return router.getRoutes().find((r) => r.name === name)?.meta;
}

function routeExistsByName(name: string): boolean {
  return router.getRoutes().some((r) => r.name === name);
}

/**
 * 登录后跳转：仅「重复导航同一目标」可忽略；`aborted`/`cancelled` 表示被守卫或其它导航打断，应视为失败。
 */
export async function replaceAfterLogin(to: Parameters<typeof router.replace>[0]) {
  try {
    await router.replace(to);
  } catch (e: unknown) {
    if (isNavigationFailure(e, NavigationFailureType.duplicated)) {
      return;
    }
    throw e;
  }
}

export function resolveHomeRouteName(preferred?: string): string | null {
  const auth = useAuthStore();
  const candidates: string[] = [];
  if (preferred?.trim()) candidates.push(preferred.trim());
  walkMenus(auth.menuTree, (n) => {
    const rn = n.route_name?.trim();
    if (rn) candidates.push(rn);
  });
  const visited = new Set<string>();
  for (const name of candidates) {
    if (visited.has(name)) continue;
    visited.add(name);
    if (!routeExistsByName(name)) continue;
    if (canNavigateToRouteName(name)) return name;
  }
  return null;
}

/** 登录成功后的跳转目标：`home_route_name` 命名路由，否则菜单路径，否则布局根。 */
export function resolvePostLoginNavigation(): RouteLocationRaw {
  const auth = useAuthStore();
  const byName = resolveHomeRouteName(auth.homeRouteName);
  if (byName && byName !== 'admin-root') return { name: byName };
  const path = menuFullPathForRouteName(auth.menuTree, auth.homeRouteName);
  if (path) return { path };
  return { name: 'admin-root' };
}

router.beforeEach(async (to, _from, next) => {
  const auth = useAuthStore();
  if (to.meta.public) {
    if (auth.token && to.name === 'login') {
      await auth.ensureMe();
      await auth.ensureTenantContext();
      syncDynamicAdminRoutes(auth.menuTree);
      return next(resolvePostLoginNavigation());
    }
    return next();
  }
  if (to.meta.requiresAuth && !auth.token) {
    return next({ name: 'login', query: { redirect: to.fullPath } });
  }
  await auth.ensureMe();
  await auth.ensureTenantContext();
  syncDynamicAdminRoutes(auth.menuTree);
  // F5 刷新深层动态路由时，先命中 fallback；注册动态路由后重试原地址。
  if (to.name === 'admin-fallback') {
    const retried = router.resolve(to.fullPath);
    if (retried.name && retried.name !== 'admin-fallback') {
      return next({ path: to.fullPath, replace: true });
    }
  }
  if (!auth.token) {
    return next({ name: 'login', query: { redirect: to.fullPath } });
  }
  if (to.name === 'admin-root') {
    const home = resolveHomeRouteName(auth.homeRouteName);
    if (home && home !== 'admin-root') return next({ name: home });
    const p = menuFullPathForRouteName(auth.menuTree, auth.homeRouteName);
    if (p && to.path !== p) return next({ path: p, replace: true });
    return next();
  }
  const pCode = to.meta.permissionCode as string | undefined;
  if (
    pCode &&
    !auth.permissionCodes.includes(pCode) &&
    !menuHasPermissionKey(auth.menuTree, pCode)
  ) {
    const home = resolveHomeRouteName(auth.homeRouteName);
    if (home) return next({ name: home });
    const p = menuFullPathForRouteName(auth.menuTree, auth.homeRouteName);
    if (p) return next({ path: p, replace: true });
    return next({ name: 'admin-root' });
  }
  next();
});

export function canNavigateToRouteName(name: string): boolean {
  if (!routeExistsByName(name)) return false;
  const code = routeMetaForName(name)?.permissionCode as string | undefined;
  if (code) {
    const auth = useAuthStore();
    if (auth.permissionCodes.includes(code)) return true;
    if (menuHasPermissionKey(auth.menuTree, code)) return true;
    return false;
  }
  return true;
}

export default router;
