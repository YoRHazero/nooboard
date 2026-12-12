import { expect, it } from 'vitest';
import type { Activity, ContentTransfer } from '../../shared/types';
import { activityKey, recentTransfers, transferRows } from './timeline';

const text: Activity = {
  id: '1',
  at: 30,
  kind: 'sent',
  sourceNoobId: null,
  title: 'sample',
  state: 'partial',
  targets: [
    { noobId: 'a', deviceName: 'Office', state: 'applied' },
    { noobId: 'b', deviceName: 'Home', state: 'unconfirmed' },
  ],
};
const task: ContentTransfer = {
  at: 20,
  completedBytes: 10,
  totalBytes: 10,
  kind: 'Files',
  peer: 'a',
  id: { session: '1', sequence: '1' },
  deviceName: 'Office',
  names: ['sample'],
  incoming: true,
  key: 'job',
  savedPaths: [],
  stage: 'Completed',
};
const started: Activity = {
  id: '2',
  at: 20,
  kind: 'received',
  sourceNoobId: 'a',
  state: 'pending',
  title: 'sample',
  contentTask: 'job',
  contentNode: 'started',
};
const finished: Activity = {
  ...started,
  id: '3',
  at: 21,
  state: 'applied',
  contentNode: 'finished',
};
const local: Activity = { ...text, kind: 'copied', id: '4' };
const log = [local, text, finished, started];
it('links the recent entry to the same chronological transfer without replaying both file events', () => {
  const recent = recentTransfers(log);
  expect(recent).toEqual([text, finished]);
  const rows = transferRows([task], log, 'all');
  expect(rows.map((row) => row.key)).toEqual(recent.map(activityKey));
  expect(rows[0]).toMatchObject({ activity: { state: 'partial', targets: text.targets } });
  expect(rows[1]).toMatchObject({ task });
});
it('filters by direction and never turns a retired file event into a text receipt', () => {
  expect(transferRows([task], log, 'receiving').map((row) => row.key)).toEqual(['job']);
  expect(transferRows([task], log, 'sending').map((row) => row.key)).toEqual(['text:1']);
  expect(transferRows([], log, 'receiving')).toEqual([]);
});
