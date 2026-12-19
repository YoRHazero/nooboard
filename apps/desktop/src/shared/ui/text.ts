import { currentLocale, t } from '../i18n/index';
export const firstLine = (text: string) =>
  text.split('\n').find((line) => line.trim()) ?? t('common:blankText');
export const characterCount = (text: string) => [...text].length;
export const clockTime = (time: number) =>
  new Intl.DateTimeFormat(currentLocale(), {
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  }).format(time);
export const fullTime = (time: number) =>
  new Intl.DateTimeFormat(currentLocale(), {
    month: 'long',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  }).format(time);

export function byteLabel(bytes: number) {
  const units = ['B', 'KiB', 'MiB', 'GiB'] as const;
  const index = Math.min(3, Math.max(0, Math.floor(Math.log2(Math.max(1, bytes)) / 10)));
  return t('common:byteSize', {
    value: Math.round((bytes / 1024 ** index) * 10) / 10,
    unit: units[index],
  });
}
