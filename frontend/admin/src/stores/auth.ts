import { t, localizedText } from '@/i18n';
import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import type { AdminMe, StaffSession } from '@/api/admin';
import type { PermissionCode } from '@/api/generated/permissions';
import { appConfig } from '@/config';
import { usePreferencesStore } from './preferences';
import { useTabsStore } from './tabs';

/** Session state only; the credential itself lives in HttpOnly cookies the script never sees. */
export const useAuthStore = defineStore('auth', () => {
  const appMode = ref<'single' | 'multi'>('multi'),
    siteNameSource = ref(appConfig.name);
  const siteNameI18n = ref<Record<string, string>>({});
  const siteName = computed(() => localizedText(siteNameSource.value, siteNameI18n.value));
  const meId = ref(''),
    meName = ref(''),
    meUsername = ref(''),
    meAvatar = ref(''),
    /** Empty for platform staff. */
    tenantId = ref(''),
    permissionCodes = ref<string[]>([]),
    csrfToken = ref(''),
    /** The account must set its own password before any other page. */
    mustChangePassword = ref(false);
  /** `null` until the startup probe ran. */
  const probed = ref<boolean | null>(null);
  const isAuthenticated = computed(() => !!meId.value);

  function applyMe(me: AdminMe) {
    appMode.value = me.app_mode;
    siteNameSource.value = me.site_name;
    siteNameI18n.value = me.site_name_i18n ?? {};
    meId.value = me.id;
    meUsername.value = me.username?.trim() ?? '';
    meName.value = me.name?.trim() || meUsername.value || t('common.user');
    meAvatar.value = typeof me.avatar === 'string' ? me.avatar.trim() : '';
    tenantId.value = me.tenant_id ?? '';
    mustChangePassword.value = !!me.must_change_password;
    usePreferencesStore().hydrate(me.preferences);
  }

  function applySession(session: StaffSession) {
    csrfToken.value = session.csrf_token;
    permissionCodes.value = session.permissions;
    applyMe(session.me);
    probed.value = true;
  }

  function applyRefresh(refresh: { permissions: string[]; csrf_token: string }) {
    csrfToken.value = refresh.csrf_token;
    permissionCodes.value = refresh.permissions;
  }

  function logout() {
    meId.value = '';
    meName.value = '';
    meUsername.value = '';
    meAvatar.value = '';
    tenantId.value = '';
    permissionCodes.value = [];
    csrfToken.value = '';
    mustChangePassword.value = false;
    probed.value = false;
    usePreferencesStore().signOut();
    useTabsStore().reset();
  }

  /** Reads the cookie session once per page load; `force` reloads the profile. */
  async function ensureSession(force = false): Promise<boolean> {
    if (probed.value !== null && !force) return isAuthenticated.value;
    const { fetchAdminMe, fetchMyPermissions } = await import('@/api/admin');
    try {
      applyMe(await fetchAdminMe(true));
      // A pending password change holds no permission; the guard sends it to the profile.
      permissionCodes.value = mustChangePassword.value ? [] : await fetchMyPermissions();
      probed.value = true;
    } catch {
      if (!force) logout();
    }
    return isAuthenticated.value;
  }

  const ensureMe = (force = false) => ensureSession(force);

  /** The one permission check; callers pass a generated `PERMISSIONS` constant. */
  function can(code: PermissionCode): boolean {
    return permissionCodes.value.includes(code);
  }

  return {
    appMode,
    siteName,
    meId,
    meName,
    meUsername,
    meAvatar,
    tenantId,
    permissionCodes,
    csrfToken,
    mustChangePassword,
    isAuthenticated,
    applySession,
    applyRefresh,
    logout,
    ensureSession,
    ensureMe,
    can,
  };
});
