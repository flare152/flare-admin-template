import { http, unwrap, type ApiResponse } from './http';

type Translations = Record<string, string>;
export type SettingValues = {
  site_name_i18n?: Translations | null;
  login_title_i18n?: Translations | null;
  login_description_i18n?: Translations | null;
  site_name: string | null;
  login_title: string | null;
  login_description: string | null;
  captcha_enabled: boolean | null;
};
export type Settings = {
  mode: 'single' | 'multi';
  scope: string | null;
  snapshot: {
    overrides: SettingValues;
    inherited: SettingValues;
    effective: SettingValues;
    revision: number;
  };
};
export type DomainBinding = { hostname: string; tenant_id: string };

const base = '/api/v1/admin/system';
/** `tenantId` empty: the platform defaults. */
const scope = (tenantId: string) => (tenantId ? { tenant_id: tenantId } : {});

export const fetchSettings = (tenantId: string) =>
  unwrap(http.get<ApiResponse<Settings>>(base + '/settings', { params: scope(tenantId) }));
export const saveSettings = (tenantId: string, overrides: SettingValues, revision: number) =>
  unwrap(
    http.put<ApiResponse<Settings>>(
      base + '/settings',
      { overrides, revision },
      { params: scope(tenantId) },
    ),
  );
export const fetchDomains = () => unwrap(http.get<ApiResponse<DomainBinding[]>>(base + '/domains'));
export const saveDomains = (bindings: DomainBinding[]) =>
  unwrap(http.put<ApiResponse<DomainBinding[]>>(base + '/domains', bindings));
