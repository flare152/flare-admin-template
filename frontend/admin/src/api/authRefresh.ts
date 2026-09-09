import axios from 'axios';
import type { AxiosRequestConfig } from 'axios';
import { useAuthStore } from '@/stores/auth';
import { isApiSuccess, type ApiResponse } from './http';
import type { AuthToken } from './admin';

const baseURL = import.meta.env.VITE_API_BASE?.replace(/\/$/, '') ?? '';

/** 无拦截器的客户端，避免续签请求触发 401 死循环 */
const bare = axios.create({
  baseURL,
  timeout: 30_000,
  headers: { 'Content-Type': 'application/json' },
});

let refreshFlight: Promise<boolean> | null = null;
let proactiveTimer: ReturnType<typeof setTimeout> | null = null;

function buildAuthHeaders(): Record<string, string> {
  const auth = useAuthStore();
  const h: Record<string, string> = {};
  if (auth.token) h.Authorization = `Bearer ${auth.token}`;
  return h;
}

/**
 * 调用 admin-api 续签。
 * 并发请求合并为单次 flight。
 */
export async function refreshStaffAccessToken(): Promise<boolean> {
  const auth = useAuthStore();
  if (!auth.token) return false;
  if (refreshFlight) return refreshFlight;
  const originalToken = auth.token;
  refreshFlight = (async () => {
    try {
      const res = await bare.post<ApiResponse<AuthToken>>(
        '/api/v1/admin/rbac/auth/refresh',
        {},
        { headers: buildAuthHeaders(), skipAuthRefresh: true },
      );
      const body = res.data;
      if (!isApiSuccess(body.code) || !body.data?.access_token) return false;
      if (auth.token !== originalToken) return false;
      auth.setToken(body.data.access_token, auth.isRemembered, body.data.expires_in);
      return true;
    } catch {
      return false;
    } finally {
      refreshFlight = null;
    }
  })();
  return refreshFlight;
}

export function clearProactiveRefresh(): void {
  if (proactiveTimer !== null) {
    clearTimeout(proactiveTimer);
    proactiveTimer = null;
  }
}

/** 在 access 将过期前约 5 分钟静默续签；成功后会再次调度。 */
export function rescheduleProactiveRefresh(): void {
  clearProactiveRefresh();
  const auth = useAuthStore();
  const exp = auth.expiresAtMs;
  if (exp == null || !auth.token) return;
  const msUntil = exp - Date.now() - 5 * 60_000;
  const delay = Math.max(15_000, msUntil);
  proactiveTimer = setTimeout(() => {
    void refreshStaffAccessToken().then((ok) => {
      if (ok) rescheduleProactiveRefresh();
    });
  }, delay);
}

/** 供 axios 401 重试：在原始 config 上带上新 Bearer。 */
export function applyRefreshedTokenToConfig(cfg: AxiosRequestConfig): void {
  const auth = useAuthStore();
  if (!auth.token) return;
  cfg.headers = cfg.headers ?? {};
  (cfg.headers as Record<string, string>).Authorization = `Bearer ${auth.token}`;
}
