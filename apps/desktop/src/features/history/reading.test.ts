import { describe, expect, it } from 'vitest';
import { t } from '../../shared/i18n';
import type { TextItem } from '../../shared/types';
import { dayLabel, readingPosition } from './reading';

const row = (id: string): TextItem => ({ id, source: 'local', text: 'duplicate', copiedAt: 0 });
describe('history reading position', () => {
  it('keeps the same record and index when messages arrive during reading', () => {
    const before = ['a', 'b', 'c'].map(row);
    const rows = [row('n2'), row('n1'), ...before];
    const { added, entries, index } = readingPosition(rows, 'a', 'b');
    expect(added).toBe(2);
    expect(entries).toEqual(before);
    expect(entries[index].id).toBe('b');
    expect(readingPosition(rows, null, null).entries[0].id).toBe('n2');
  });
  it('does not hold on to deleted text or count an appended page as arrivals', () => {
    const older = readingPosition(['a', 'c', 'd'].map(row), 'a', 'b');
    expect(older.index).toBe(-1);
    expect(older.added).toBe(0);
    expect(readingPosition([row('c')], 'a', 'b').entries.map((r) => r.id)).toEqual(['c']);
    expect(readingPosition([], 'a', 'a').entries).toEqual([]);
  });
  it('uses local calendar dates, including a year boundary', () => {
    const now = new Date(2026, 0, 1, 0, 2);
    expect(dayLabel(now.getTime(), now)).toBe(t('history:today'));
    expect(dayLabel(new Date(2025, 11, 31, 23, 53).getTime(), now)).toBe(t('history:yesterday'));
    expect(dayLabel(new Date(2025, 11, 30, 23, 59).getTime(), now)).toContain('2025');
  });
});
