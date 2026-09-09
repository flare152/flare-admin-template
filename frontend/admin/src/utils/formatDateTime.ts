import { localizedDateTime } from '@/i18n';
/** Display UTC/ISO timestamps in the user's selected language and local time zone. */
export function formatDateTime(value: unknown): string {
  if (value == null || value === '') return '—';
  return localizedDateTime(
    value instanceof Date || typeof value === 'number' ? value : String(value),
  );
}
