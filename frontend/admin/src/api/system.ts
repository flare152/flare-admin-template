import { localizedDateTime } from '@/i18n';
import { http, unwrap, type ApiResponse } from './http';
export interface Page<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
}
export interface DictionaryItem {
  label: string;
  label_i18n?: Record<string, string>;
  value: string;
  sort_order: number;
  is_active: boolean;
}
export interface DictionaryCategory {
  name_i18n?: Record<string, string>;
  id: string;
  code: string;
  name: string;
  sort_order: number;
  dictionary_count: number;
}
export interface Dictionary {
  name_i18n?: Record<string, string>;
  category_id: string | null;
  id: string;
  code: string;
  name: string;
  description: string;
  description_i18n?: Record<string, string>;
  is_active: boolean;
  item_count?: number;
  items: DictionaryItem[];
  updated_at: number;
}
export interface Job {
  id: string;
  name: string;
  handler: string;
  cron: string;
  enabled: boolean;
  params: Record<string, unknown>;
  next_run_at: number;
  run_requested: boolean;
  lease_until: number;
}
export interface JobRun {
  id: string;
  status: string;
  trigger_source: string;
  started_at: number;
  finished_at: number;
  output: unknown;
}
export interface OperationLog {
  id: string;
  request_id: string;
  actor_name: string;
  method: string;
  path: string;
  status: number;
  duration_ms: number;
  created_at: number;
  ip: string;
}
const base = '/api/v1/admin/system';
export const systemGet = <T>(path: string, params?: Record<string, unknown>) =>
  unwrap(http.get<ApiResponse<T>>(base + path, { params }));
export const systemSave = <T>(path: string, body: unknown, id?: string) =>
  unwrap(
    id
      ? http.put<ApiResponse<T>>(base + path + '/' + id, body)
      : http.post<ApiResponse<T>>(base + path, body),
  );
export const systemDelete = (path: string, id: string) =>
  unwrap(http.delete<ApiResponse<string>>(base + path + '/' + id));
export const triggerJob = (id: string) =>
  unwrap(http.post<ApiResponse<string>>(base + '/jobs/' + id + '/run'));
export const dateTime = (value: number) => (value ? localizedDateTime(value) : '—');
