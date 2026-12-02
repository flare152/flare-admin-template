import { locale } from '@/i18n';
import { AppError, normalizeError } from './errors';
export { AppError, errorMessage } from './errors';
import axios, { type AxiosError, type InternalAxiosRequestConfig } from 'axios';
import { useAuthStore } from '@/stores/auth';

const baseURL = import.meta.env.VITE_API_BASE?.replace(/\/$/, '') ?? '';

/** Header carrying the double-submit nonce from the readable `__Host-flare_staff_csrf` cookie. */
const CSRF_HEADER = 'x-csrf-token';

/** The CSRF nonce the browser holds, or the one the last session response carried. */
export function csrfToken(): string {
  try {
    const match = document.cookie.match(/(?:^|;\s*)__Host-flare_staff_csrf=([^;]+)/);
    if (match?.[1]) return decodeURIComponent(match[1]);
  } catch {
    // No document or cookie access denied: fall back to the remembered nonce.
  }
  return useAuthStore().csrfToken;
}

export const http = axios.create({
  baseURL,
  timeout: 30_000,
  headers: { 'Content-Type': 'application/json' },
  // The staff session is an HttpOnly cookie; nothing is attached from script-readable storage.
  withCredentials: true,
});

http.interceptors.request.use((config) => {
  config.headers['Accept-Language'] = locale.value;
  const method = (config.method ?? 'get').toLowerCase();
  // MFA completion carries its own challenge-bound nonce, set by the caller.
  if (method !== 'get' && method !== 'head' && !config.headers[CSRF_HEADER]) {
    const nonce = csrfToken();
    if (nonce) config.headers[CSRF_HEADER] = nonce;
  }
  return config;
});

function isLoginRequestUrl(url: string): boolean {
  return /\/auth\/session(\/mfa)?$/.test(url);
}

function isAuthRefreshUrl(url: string): boolean {
  return url.includes('/auth/session/refresh');
}

let refreshFlight: Promise<boolean> | null = null;

/** Rotates the session cookies once; concurrent callers share one request. */
export function refreshStaffSession(): Promise<boolean> {
  refreshFlight ??= (async () => {
    try {
      const { data: body } = await http.post<
        ApiResponse<{ permissions: string[]; csrf_token: string }>
      >('/api/v1/admin/auth/session/refresh', {}, { skipAuthRefresh: true });
      if (!isApiSuccess(body.code) || !body.data) return false;
      useAuthStore().applyRefresh(body.data);
      return true;
    } catch {
      return false;
    } finally {
      refreshFlight = null;
    }
  })();
  return refreshFlight;
}

http.interceptors.response.use(
  (res) => res,
  async (err: AxiosError) => {
    const status = err.response?.status;
    const cfg = err.config as InternalAxiosRequestConfig | undefined;
    const url = String(cfg?.url ?? '');

    if (status === 429 && cfg && cfg.method === 'get' && !cfg._rateLimitRetried) {
      cfg._rateLimitRetried = true;
      const raw = err.response?.headers?.['retry-after'];
      const sec = typeof raw === 'string' ? parseInt(raw, 10) : Number(raw);
      const waitMs = Number.isFinite(sec) && sec > 0 ? Math.min(sec * 1000, 10_000) : 2000;
      await new Promise((r) => setTimeout(r, waitMs));
      return http.request(cfg);
    }

    if (
      status === 401 &&
      cfg &&
      !cfg.skipAuthRefresh &&
      !cfg._authRefreshAttempted &&
      !isLoginRequestUrl(url) &&
      !isAuthRefreshUrl(url) &&
      // Rotation needs the readable double-submit nonce; without one this is an anonymous visit.
      Boolean(csrfToken())
    ) {
      cfg._authRefreshAttempted = true;
      // The CSRF nonce survives rotation; the request interceptor re-reads it on retry.
      if (await refreshStaffSession()) return http.request(cfg);
    }

    const auth = useAuthStore();
    if (status === 401 && auth.isAuthenticated && !cfg?.skipAuthLogout && !isLoginRequestUrl(url)) {
      auth.logout();
      void import('@/router').then((m) => m.default.replace({ name: 'login' }));
    }
    return Promise.reject(axios.isCancel(err) ? err : normalizeError(err));
  },
);

/** Header for routes that require a stated reason (percent-encoded UTF-8). */
export function auditReason(reason: string) {
  return { 'x-audit-reason': encodeURIComponent(reason) };
}

/** Success is always `code === 200`. */
export function isApiSuccess(code: number): boolean {
  return code === 200;
}

export interface ApiErrorI18n {
  message_key: string;
  business_code?: string;
  request_id?: string | null;
  error_code: number;
  category: string;
  timestamp: number;
  params?: Record<string, string> | null;
  details?: string | null;
}

export interface ApiResponse<T> {
  code: number;
  data: T | null;
  /** Localized error text. */
  message?: string | null;
  /** Stable error reason key. */
  reason?: string | null;
  track?: string | null;
  error?: ApiErrorI18n | null;
}

/** Some commands answer `data: null`; success is decided by `code` alone. */
export async function unwrap<T>(p: Promise<{ data: ApiResponse<T> }>): Promise<T> {
  const { data: body } = await p;
  if (!isApiSuccess(body.code)) throw new AppError(body);
  return body.data as T;
}

declare module 'axios' {
  interface AxiosRequestConfig {
    /** Do not try a session refresh on 401 (refresh itself, session probes). */
    skipAuthRefresh?: boolean;
    /** The caller decides what a 401 means (session probe on startup). */
    skipAuthLogout?: boolean;
    _authRefreshAttempted?: boolean;
    _rateLimitRetried?: boolean;
  }
}
