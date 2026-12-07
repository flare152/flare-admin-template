import { http, unwrap, type ApiResponse } from './http';
import type { StoredPreferences } from '@/utils/preferences';

type Translations = Record<string, string>;
export interface AdminMe {
  app_mode: 'single' | 'multi';
  site_name: string;
  site_name_i18n?: Translations;
  id: string;
  username: string;
  name: string;
  display_name: string;
  avatar?: string | null;
  phone?: string | null;
  email?: string | null;
  account_kind?: string;
  tenant_id?: string | null;
  must_change_password?: boolean;
  /** Only the keys this account changed. */
  preferences?: StoredPreferences;
}
export interface StaffScope {
  tenant_id: string | null;
  resources: '*' | string[];
}
export interface StaffSession {
  status: 'authenticated';
  csrf_token: string;
  expires_in: number;
  refresh_expires_in: number;
  me: AdminMe;
  permissions: string[];
  roles: string[];
  scope: StaffScope;
}
export interface MfaChallenge {
  status: 'mfa_required';
  challenge: string;
  csrf_token: string;
  expires_in: number;
}
export interface LoginOptions {
  mode: 'single' | 'multi';
  apply_open: boolean;
  captcha: { required: boolean; provider: 'cap'; api_endpoint: string | null };
  settings: {
    site_name: string;
    site_name_i18n?: Translations;
    login_title: string;
    login_title_i18n?: Translations;
    login_description: string;
    login_description_i18n?: Translations;
    captcha_enabled: boolean;
  };
}

const auth = '/api/v1/admin/auth';
const me = '/api/v1/admin/me';

export const loginOptions = () =>
  unwrap(http.get<ApiResponse<LoginOptions>>(auth + '/options', { skipAuthRefresh: true }));
export const login = (username: string, password: string, captcha_token?: string) =>
  unwrap(
    http.post<ApiResponse<StaffSession | MfaChallenge>>(auth + '/session', {
      username,
      password,
      captcha_token: captcha_token ?? null,
    }),
  );
/** The second step is bound to the challenge's own CSRF nonce, not a staff cookie. */
export const completeMfaLogin = (challenge: MfaChallenge, code: string) =>
  unwrap(
    http.post<ApiResponse<StaffSession>>(
      auth + '/session/mfa',
      { challenge: challenge.challenge, code },
      { headers: { 'x-csrf-token': challenge.csrf_token } },
    ),
  );
export const revokeSession = () => http.post(auth + '/logout', {}, { skipAuthRefresh: true });

export const fetchAdminMe = (probe = false) =>
  unwrap(http.get<ApiResponse<AdminMe>>(me, { skipAuthLogout: probe }));
export interface ProfileUpdate {
  display_name: string;
  avatar?: string | null;
  phone?: string | null;
  email?: string | null;
  password?: string;
  current_password?: string;
}
export const updateAdminMe = (body: ProfileUpdate) =>
  unwrap(http.put<ApiResponse<AdminMe>>(me, body));
/** Replaces the caller's own preferences with `body` (only changed keys). */
export const savePreferences = (body: StoredPreferences) =>
  unwrap(http.put<ApiResponse<StoredPreferences>>(me + '/preferences', body));
export const fetchMyPermissions = () =>
  unwrap(http.get<ApiResponse<string[]>>(me + '/permissions'));

export interface MyNotice {
  id: string;
  title: string;
  body: string;
  level: 'info' | 'warning' | 'critical';
  starts_at: number | null;
  ends_at: number | null;
  created_at: number;
}
export const fetchMyNotices = () => unwrap(http.get<ApiResponse<MyNotice[]>>(me + '/notices'));

export interface PersonalToken {
  id: string;
  name: string;
  created_at: number;
  expires_at: number;
  last_used_at: number | null;
  revoked_at: number | null;
}
export const listMyTokens = () => unwrap(http.get<ApiResponse<PersonalToken[]>>(me + '/tokens'));
export const createMyToken = (name: string, expires_in_days: number | null) =>
  unwrap(
    http.post<ApiResponse<PersonalToken & { token: string }>>(me + '/tokens', {
      name,
      expires_in_days,
    }),
  );
export const revokeMyToken = (id: string) =>
  unwrap(http.delete<ApiResponse<string>>(me + '/tokens/' + encodeURIComponent(id)));

/** The authenticator apps an employee can bind; Google and Microsoft get SHA-1 codes, Flare SHA-256. */
export const MFA_AUTHENTICATORS = ['google', 'microsoft', 'flare'] as const;
export type MfaAuthenticator = (typeof MFA_AUTHENTICATORS)[number];
export interface MfaStatus {
  configured: boolean;
  enabled: boolean;
  /** The app the enabled credential was bound with. */
  authenticator: MfaAuthenticator | null;
  enrollment_expires_at: number | null;
  verified_until: number | null;
  recovery_codes_remaining: number;
}
export const fetchMfaStatus = () => unwrap(http.get<ApiResponse<MfaStatus>>(me + '/mfa'));
export const startMfaEnrollment = (current_password: string, authenticator: MfaAuthenticator) =>
  unwrap(
    http.post<ApiResponse<{ provisioning_uri: string; expires_at: number }>>(
      me + '/mfa/enrollment',
      { current_password, authenticator },
    ),
  );
export const confirmMfa = (code: string) =>
  unwrap(http.post<ApiResponse<{ recovery_codes: string[] }>>(me + '/mfa/confirm', { code }));
export const verifyMfa = (code: string) =>
  unwrap(http.post<ApiResponse<MfaStatus>>(me + '/mfa/verify', { code }));
export const disableMfa = (current_password: string, code: string) =>
  unwrap(http.delete<ApiResponse<unknown>>(me + '/mfa', { data: { current_password, code } }));
