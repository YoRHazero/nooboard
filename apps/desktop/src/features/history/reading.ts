import type { TextItem } from '../../shared/types';
import { currentLocale, t } from '../../shared/i18n';

export function dayLabel(time: number, now = new Date()) {
  const date = new Date(time);
  if (date.toDateString() === now.toDateString()) return t('history:today');
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (date.toDateString() === yesterday.toDateString()) return t('history:yesterday');
  return new Intl.DateTimeFormat(currentLocale(), {
    month: 'short',
    day: 'numeric',
    year: date.getFullYear() !== now.getFullYear() ? 'numeric' : undefined,
  }).format(date);
}

// Store only IDs as a reading position. Removed clipboard text must never
// survive in a second list when the history query is reset.
export function readingPosition(
  rows: readonly TextItem[],
  first: string | null,
  selected: string | null,
) {
  const added = first
    ? Math.max(
        0,
        rows.findIndex((r) => r.id === first),
      )
    : 0;
  const entries = rows.slice(added);
  const index = entries.findIndex((r) => r.id === selected);
  return { entries, added, index };
}
