/** ISO / RFC3339 时间格式化为 `YYYY-MM-DD HH:mm:ss`（本地时区） */

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function toParseableString(value: unknown): string | null {
  if (value == null || value === '') return null;
  if (typeof value === 'string') return value;
  if (typeof value === 'number' && Number.isFinite(value)) return new Date(value).toISOString();
  if (value instanceof Date) return value.toISOString();
  return String(value);
}

export function formatDateTime(value: unknown): string {
  const s = toParseableString(value);
  if (s == null) return '—';
  const d = new Date(s);
  if (Number.isNaN(d.getTime())) return s;
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
}
