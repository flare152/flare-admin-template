import { t, localizedText } from '@/i18n';
import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import { resetDynamicAdminRoutes } from '@/router';
import type { AdminMenuNode } from '@/api/admin';

import { appConfig } from '@/config';
const STORAGE_KEY = appConfig.storagePrefix + '_token';
const SESSION_KEY = appConfig.storagePrefix + '_token_sess';

function readInitialToken(): string {
  return localStorage.getItem(STORAGE_KEY) ?? sessionStorage.getItem(SESSION_KEY) ?? '';
}

function decodeJwtPayload(jwt: string): Record<string, unknown> | null {
  try {
    const seg = jwt.split('.')[1];
    if (!seg) return null;
    return JSON.parse(atob(seg.replace(/-/g, '+').replace(/_/g, '/'))) as Record<string, unknown>;
  } catch {
    return null;
  }
}

function decodeJwtExpMs(jwt: string): number | null {
  const json = decodeJwtPayload(jwt);
  const exp = json?.exp;
  return typeof exp === 'number' ? exp * 1000 : null;
}

/** 与后端 `AccessTokenClaims.tenant_id` 对齐。 */
function decodeJwtTenantId(jwt: string): string | null {
  const json = decodeJwtPayload(jwt);
  const tid = json?.tenant_id;
  return typeof tid === 'string' && tid.trim() ? tid.trim() : null;
}

function initialTenantIdFromStorage(): string {
  const t = readInitialToken();
  return decodeJwtTenantId(t) ?? '';
}

export const useAuthStore = defineStore('auth', () => {
  const token = ref<string>(readInitialToken());
  const appMode = ref<'single' | 'multi'>('multi'),
    siteNameSource = ref(appConfig.name || t('app.name'));
  const siteNameI18n = ref<Record<string, string>>({});
  const siteName = computed(() => localizedText(siteNameSource.value, siteNameI18n.value));
  const meId = ref<string>('');
  /** 展示名（优先真实姓名） */
  const meName = ref<string>('');
  const meUsername = ref<string>('');
  /** 头像 URL（`/admin/me` 返回的 `avatar`） */
  const meAvatar = ref<string>('');
  const tenantId = ref<string>(initialTenantIdFromStorage());
  const permissionCodes = ref<string[]>([]);
  const menuTree = ref<AdminMenuNode[]>([]);
  const homeRouteName = ref<string>('overview');
  /** 与 `tenantId` 一致时表示该租户下已成功拉过 `/me/navigation`，避免路由守卫与布局重复请求 */
  const navigationFetchedForTenant = ref<string | null>(null);
  const meLoading = ref(false);
  /** access 过期时间（毫秒时间戳），用于静默续签调度 */
  const expiresAtMs = ref<number | null>(token.value ? decodeJwtExpMs(token.value) : null);

  const isAuthenticated = computed(() => !!token.value);
  /** 与当前 token 绑定的存储方式（用于续签后写回同一介质） */
  const isRemembered = computed(() => !!localStorage.getItem(STORAGE_KEY));

  /**
   * @param remember true 写入 localStorage；false 仅当前浏览器会话 sessionStorage
   * @param expiresInSecs 服务端 `expires_in`；缺省时尝试从 JWT `exp` 解析
   */
  function setToken(t: string, remember = true, expiresInSecs?: number) {
    navigationFetchedForTenant.value = null;
    token.value = t;
    if (remember) {
      localStorage.setItem(STORAGE_KEY, t);
      sessionStorage.removeItem(SESSION_KEY);
    } else {
      sessionStorage.setItem(SESSION_KEY, t);
      localStorage.removeItem(STORAGE_KEY);
    }
    if (expiresInSecs != null && expiresInSecs > 0) {
      expiresAtMs.value = Date.now() + expiresInSecs * 1000;
    } else {
      expiresAtMs.value = decodeJwtExpMs(t);
    }
    const tid = decodeJwtTenantId(t);
    setTenantId(tid || '');
    queueMicrotask(() => {
      void import('@/api/authRefresh').then((m) => m.rescheduleProactiveRefresh());
    });
  }

  function logout() {
    resetDynamicAdminRoutes();
    void import('@/api/authRefresh').then((m) => m.clearProactiveRefresh());
    expiresAtMs.value = null;
    token.value = '';
    meId.value = '';
    meName.value = '';
    meUsername.value = '';
    meAvatar.value = '';
    permissionCodes.value = [];
    menuTree.value = [];
    homeRouteName.value = 'overview';
    navigationFetchedForTenant.value = null;
    tenantId.value = '';
    localStorage.removeItem(STORAGE_KEY);
    sessionStorage.removeItem(SESSION_KEY);
  }

  /** 拉取 `/admin/me`，写入当前用户 id；无 token 时清空 */
  async function ensureMe(force = false) {
    if (!token.value) {
      return;
    }
    if (!force && meId.value) return;
    meLoading.value = true;
    try {
      const { fetchAdminMe } = await import('@/api/admin');
      const me = await fetchAdminMe();
      appMode.value = me.app_mode;
      siteNameSource.value = me.site_name;
      siteNameI18n.value = me.site_name_i18n ?? {};
      meId.value = me.id;
      meUsername.value = me.username?.trim() ?? '';
      const display = me.name?.trim();
      meName.value = display || meUsername.value || t('common.user');
      meAvatar.value = typeof me.avatar === 'string' ? me.avatar.trim() : '';
    } catch {
      meId.value = '';
      meName.value = '';
      meUsername.value = '';
      meAvatar.value = '';
    } finally {
      meLoading.value = false;
    }
  }

  function applyJwtTenantId(id: string) {
    if (tenantId.value !== id) {
      navigationFetchedForTenant.value = null;
    }
    tenantId.value = id;
  }

  /** 租户上下文只能来自 JWT；保留方法用于兼容旧调用，但不允许手动切换。 */
  function setTenantId(v: string) {
    const id = v.trim();
    const jwtTid = token.value ? (decodeJwtTenantId(token.value) ?? '') : '';
    if (id === jwtTid) applyJwtTenantId(id);
  }

  /** 与 `refreshNavigation` 相同：权限码仅从 `/me/navigation` 的 `permission_codes` 更新。 */
  async function refreshMyPermissions() {
    navigationFetchedForTenant.value = null;
    await refreshNavigation();
  }

  async function refreshNavigation() {
    if (!token.value || !meId.value) {
      menuTree.value = [];
      permissionCodes.value = [];
      homeRouteName.value = 'overview';
      return;
    }
    try {
      const { fetchAdminNavigation } = await import('@/api/admin');
      const nav = await fetchAdminNavigation();
      menuTree.value = nav.menus || [];
      homeRouteName.value = nav.home_route_name || 'overview';
      permissionCodes.value = Array.isArray(nav.permission_codes) ? nav.permission_codes : [];
      navigationFetchedForTenant.value = tenantId.value || '__global__';
    } catch {
      menuTree.value = [];
      permissionCodes.value = [];
    }
  }

  function hasButton(code: string): boolean {
    return !!code && permissionCodes.value.includes(code);
  }

  if (token.value) {
    queueMicrotask(() => {
      void import('@/api/authRefresh').then((m) => m.rescheduleProactiveRefresh());
    });
  }

  async function ensureTenantContext() {
    if (!token.value) {
      permissionCodes.value = [];
      return;
    }
    const navKey = tenantId.value || '__global__';
    if (navigationFetchedForTenant.value === navKey) {
      return;
    }
    await refreshNavigation();
  }

  return {
    token,
    appMode,
    siteName,
    expiresAtMs,
    meId,
    meName,
    meUsername,
    meAvatar,
    tenantId,
    permissionCodes,
    menuTree,
    homeRouteName,
    meLoading,
    isAuthenticated,
    isRemembered,
    setToken,
    logout,
    ensureMe,
    setTenantId,
    refreshMyPermissions,
    refreshNavigation,
    hasButton,
    ensureTenantContext,
  };
});
