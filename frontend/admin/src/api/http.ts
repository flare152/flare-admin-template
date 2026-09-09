import { t, locale, systemText, i18n } from '@/i18n';
import axios, { type AxiosError, type InternalAxiosRequestConfig } from 'axios';
import { useAuthStore } from '@/stores/auth';

const baseURL = import.meta.env.VITE_API_BASE?.replace(/\/$/, '') ?? '';

export const http = axios.create({
  baseURL,
  timeout: 30_000,
  headers: { 'Content-Type': 'application/json' },
});

http.interceptors.request.use((config) => {
  const auth = useAuthStore();
  config.headers['Accept-Language'] = locale.value;
  if (auth.token) {
    config.headers.Authorization = `Bearer ${auth.token}`;
  }
  return config;
});

function isLoginRequestUrl(url: string): boolean {
  return url.includes('/rbac/auth/login');
}

function isAuthRefreshUrl(url: string): boolean {
  return url.includes('/rbac/auth/refresh') || url.includes('/auth/refresh');
}

function attachUnauthorizedRecovery(client: typeof http) {
  client.interceptors.response.use(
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
        return client.request(cfg);
      }

      if (
        status === 401 &&
        cfg &&
        !cfg.skipAuthRefresh &&
        !cfg._authRefreshAttempted &&
        !isLoginRequestUrl(url) &&
        !isAuthRefreshUrl(url)
      ) {
        cfg._authRefreshAttempted = true;
        const { refreshStaffAccessToken, applyRefreshedTokenToConfig } =
          await import('./authRefresh');
        const ok = await refreshStaffAccessToken();
        if (ok) {
          applyRefreshedTokenToConfig(cfg);
          return client.request(cfg);
        }
      }

      if (status === 401 && !isLoginRequestUrl(url)) {
        const auth = useAuthStore();
        auth.logout();
        void import('@/router').then((m) => m.default.replace({ name: 'login' }));
      }
      const body = err.response?.data as ApiResponse<unknown> | undefined;
      if (body) err.message = unwrapErrorMessage(body);
      else if (!err.response) err.message = t('network.error');
      return Promise.reject(err);
    },
  );
}

attachUnauthorizedRecovery(http);

/** 与后端 `iam_core::ApiResponse` 对齐：成功固定为 `code === 200`。 */
export function isApiSuccess(code: number): boolean {
  return code === 200;
}

export interface ApiErrorI18n {
  message_key: string;
  error_code: number;
  category: string;
  timestamp: number;
  params?: Record<string, string> | null;
  details?: string | null;
}

export interface ApiResponse<T> {
  code: number;
  data: T | null;
  /** 错误说明（flare：`message`） */
  message?: string | null;
  /** 错误原因键（flare：`reason`） */
  reason?: string | null;
  track?: string | null;
  error?: ApiErrorI18n | null;
}

function unwrapErrorMessage(body: ApiResponse<unknown>): string {
  const key = body.error?.message_key;
  if (key && i18n.global.te(key)) return t(key, body.error?.params ?? {});
  const m = body.message ?? body.reason;
  if (typeof m === 'string' && m.trim()) return systemText(m);
  return t('请求失败 ({p0})', { p0: body.code });
}

export async function unwrap<T>(p: Promise<{ data: ApiResponse<T> }>): Promise<T> {
  const { data: body } = await p;
  if (!isApiSuccess(body.code) || body.data === null) {
    throw new Error(unwrapErrorMessage(body));
  }
  return body.data;
}

declare module 'axios' {
  interface AxiosRequestConfig {
    /** 为 true 时不做 401 续签重试（续签请求自身等） */
    skipAuthRefresh?: boolean;
    _authRefreshAttempted?: boolean;
    _rateLimitRetried?: boolean;
  }
}
