import { localizedDateTime } from '@/i18n';

/** A server timestamp in the current locale; `0` means not set. */
export const dateTime = (value: number) => (value ? localizedDateTime(value) : '—');
