import { auditReason, http, unwrap, type ApiResponse } from './http';
import type { Page } from './system';

export type NoticeLevel = 'info' | 'warning' | 'critical';
export interface NoticeInput {
  title: string;
  body: string;
  level: NoticeLevel;
  /** `*` for every employee, or explicit employee IDs. */
  audience: '*' | string[];
  starts_at: number | null;
  ends_at: number | null;
  is_active: boolean;
}
export interface Notice extends NoticeInput {
  id: string;
  created_by: string;
  created_at: number;
  updated_at: number;
}
const base = '/api/v1/admin/notices';
export const listNotices = (page: number, page_size: number, keyword?: string) =>
  unwrap(http.get<ApiResponse<Page<Notice>>>(base, { params: { page, page_size, keyword } }));
export const saveNotice = (input: NoticeInput, id?: string) =>
  unwrap(
    id
      ? http.put<ApiResponse<Notice>>(`${base}/${encodeURIComponent(id)}`, input)
      : http.post<ApiResponse<Notice>>(base, input),
  );
export const deleteNotice = (id: string, reason: string) =>
  unwrap(
    http.delete<ApiResponse<unknown>>(`${base}/${encodeURIComponent(id)}`, {
      headers: auditReason(reason),
    }),
  );
