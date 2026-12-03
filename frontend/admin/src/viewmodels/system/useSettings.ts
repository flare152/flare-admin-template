import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import { listTenants } from '@/api/iam';
import {
  fetchDomains,
  fetchSettings,
  saveDomains as putDomains,
  saveSettings,
  type DomainBinding,
  type SettingValues,
  type Settings,
} from '@/api/settings';
import { useAuthStore } from '@/stores/auth';

export function useSettings() {
  const auth = useAuthStore(),
    message = useMessage(),
    loading = ref(false),
    saving = ref(false),
    error = ref(''),
    selected = ref(''),
    data = ref<Settings>(),
    values = ref<SettingValues>({
      site_name: null,
      login_title: null,
      login_description: null,
      captcha_enabled: null,
    });
  const tenants = ref<{ label: string; value: string }[]>([]),
    bindings = ref<DomainBinding[]>([]),
    domainSaving = ref(false),
    domainsReady = ref(false);
  const isPlatform = computed(() => !auth.tenantId && auth.appMode === 'multi');
  const canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_SETTINGS_UPDATE));
  /** Login domains are a platform capability with their own code. */
  const canDomains = computed(
    () => isPlatform.value && auth.can(PERMISSIONS.ADMIN_RBAC_TENANTS_DOMAINS),
  );
  const scopes = computed(() => [{ label: t('settings.defaults'), value: '' }, ...tenants.value]);
  async function load() {
    loading.value = true;
    error.value = '';
    data.value = undefined;
    try {
      data.value = await fetchSettings(selected.value);
      values.value = { ...data.value.snapshot.overrides };
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }
  async function save() {
    if (!data.value) return;
    saving.value = true;
    try {
      data.value = await saveSettings(selected.value, values.value, data.value.snapshot.revision);
      values.value = { ...data.value.snapshot.overrides };
      await auth.ensureMe(true);
      message.success(t('settings.saved'));
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  async function saveDomains() {
    domainSaving.value = true;
    try {
      bindings.value = await putDomains(bindings.value);
      message.success(t('settings.domainsSaved'));
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      domainSaving.value = false;
    }
  }
  async function loadPlatform() {
    if (!isPlatform.value) return;
    domainsReady.value = false;
    try {
      const [rows, domains] = await Promise.all([
        auth.can(PERMISSIONS.CATALOG_TENANTS_READ) ? listTenants({ limit: 100 }) : [],
        canDomains.value ? fetchDomains() : [],
      ]);
      tenants.value = rows.map((r) => ({
        label: r.name + ' (' + r.code + ')',
        value: r.tenant_id,
      }));
      bindings.value = domains;
      domainsReady.value = true;
    } catch (e) {
      message.error(t('settings.domainsLoadFailed', { reason: errorMessage(e) }));
    }
  }
  async function start() {
    await load();
    await loadPlatform();
  }
  return {
    auth,
    loading,
    saving,
    error,
    selected,
    data,
    values,
    tenants,
    bindings,
    domainSaving,
    domainsReady,
    isPlatform,
    canUpdate,
    canDomains,
    scopes,
    load,
    save,
    saveDomains,
    loadPlatform,
    start,
  };
}
