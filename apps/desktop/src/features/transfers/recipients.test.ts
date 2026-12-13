import { expect, it } from 'vitest';
import { createSeed } from '../../preview/seed';
import { recipients } from './recipients';

const [studio, second, laptop] = createSeed().peers;
const peers = [studio, second, laptop];
const ids = [studio.noobId, laptop.noobId];

it('distinguishes duplicate names by full or partial ID while keeping hidden selections', () => {
  const query = '  ' + studio.deviceName + ' ' + second.noobId.slice(0, 8).toUpperCase();
  const result = recipients(peers, ids, 'all', query);
  expect(result.rows).toEqual([second]);
  expect(result.chosen).toEqual(new Set(ids));
  expect(result.counts).toEqual({ all: 3, selected: 2, available: 2 });
  expect(recipients(peers, ids, 'selected', query).rows).toEqual([]);
  expect(recipients(peers, ids, 'all', laptop.noobId).rows).toEqual([laptop]);
});

it('preserves paired order, includes offline picks in review and skips forgotten devices', () => {
  const result = recipients(peers, [laptop.noobId, 'removed', studio.noobId], 'selected', '  ');
  expect(result.rows).toEqual([studio, laptop]);
  expect(result.counts.selected).toBe(2);
  expect(recipients(peers, [], 'selected', '').rows).toEqual([]);
  expect(recipients([], ids, 'all', '').counts).toEqual({ all: 0, available: 0, selected: 0 });
});

it('checks whether devices accept incoming content independently of online status', () => {
  const off = { ...second, accepting: false };
  const result = recipients([studio, off, laptop], ids, 'available', '');
  expect(result.rows).toEqual([studio]);
  expect(result.counts).toEqual({ all: 3, available: 1, selected: 2 });
});

it('matches independent search terms and width variants across a large address book', () => {
  const group = Array.from({ length: 128 }, (_, i) => ({
    ...studio,
    deviceName: 'Room ' + (i + 1) + ' Labs',
    noobId: i.toString(16).padStart(64, '0'),
  }));
  const hundreds = group.slice(0, 100).map((p) => p.noobId);
  const result = recipients(group, hundreds, 'all', 'LABS １２８ room');
  expect(result.rows).toEqual([group.at(-1)]);
  expect(result.counts).toEqual({ all: 128, available: 128, selected: 100 });
  expect(recipients(group, hundreds, 'selected', '128').rows).toEqual([]);
});
