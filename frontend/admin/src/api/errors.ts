import axios from 'axios';
import { t, i18n, systemText } from '@/i18n';
import type { ApiResponse } from './http';

/** Transport metadata remains available even when a page only displays message. */
export class AppError extends Error {
  readonly status: number;
  readonly messageKey?: string;
  readonly businessCode?: string;
  readonly requestId?: string;
  readonly category?: string;
  readonly params: Record<string, string>;
  constructor(body: Partial<ApiResponse<unknown>>, status = 0, requestId?: string) {
    super();
    this.name = 'AppError';
    this.status = status || body.code || 0;
    this.messageKey = body.error?.message_key;
    this.businessCode = body.error?.business_code ?? this.messageKey;
    this.requestId = body.error?.request_id ?? requestId;
    this.category = body.error?.category;
    this.params = body.error?.params ?? {};
    const fallback = body.message;
    Object.defineProperty(this, 'message', {
      configurable: true,
      get: () => {
        if (this.messageKey && i18n.global.te(this.messageKey))
          return t(this.messageKey, this.params);
        if (typeof fallback === 'string' && fallback.trim()) return systemText(fallback);
        return t('请求失败 ({p0})', { p0: this.status });
      },
    });
  }
}

export function normalizeError(error: unknown): AppError {
  if (error instanceof AppError) return error;
  if (axios.isAxiosError(error)) {
    const response = error.response;
    if (!response)
      return new AppError({
        error: {
          message_key:
            error.code === 'ECONNABORTED' || error.code === 'ETIMEDOUT'
              ? 'error.network.timeout'
              : 'network.error',
          error_code: 0,
          category: 'network',
          timestamp: Date.now(),
        },
      });
    const body = response.data && typeof response.data === 'object' ? response.data : {};
    return new AppError(body, response.status, response.headers?.['x-request-id']);
  }
  return new AppError({
    message: error instanceof Error ? systemText(error.message) : t('请求失败，请重试'),
  });
}
/** Cancellation is not a failed operation; do not show a toast for it. */
export function errorMessage(error: unknown): string {
  return axios.isCancel(error) ? '' : normalizeError(error).message;
}

/** One notification per operation; canceled requests stay silent. */
export function notifyError(error: unknown, notify: (message: string) => unknown): void {
  const message = errorMessage(error);
  if (message) notify(message);
}
