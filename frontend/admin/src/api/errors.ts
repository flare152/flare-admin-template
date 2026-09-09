import axios from 'axios';
import { t } from '@/i18n';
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
    // Server owns business translations. Preserve the response language and metadata.
    this.message =
      typeof body.message === 'string' && body.message.trim()
        ? body.message
        : t('common.requestFailedStatus', { p0: this.status });
  }
}

export function normalizeError(error: unknown): AppError {
  if (error instanceof AppError) return error;
  if (axios.isAxiosError(error)) {
    const response = error.response;
    if (!response) {
      const key =
        error.code === 'ECONNABORTED' || error.code === 'ETIMEDOUT'
          ? 'network.timeout'
          : 'network.error';
      return new AppError({
        message: t(key),
        error: {
          message_key: key,
          error_code: 0,
          category: 'network',
          timestamp: Date.now(),
        },
      });
    }
    const body = response.data && typeof response.data === 'object' ? response.data : {};
    return new AppError(body, response.status, response.headers?.['x-request-id']);
  }
  return new AppError({
    message: error instanceof Error ? error.message : t('common.requestFailed'),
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
