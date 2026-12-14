import { expect, it } from 'vitest';
import { createSeed } from '../../preview/seed';
import type { ContentTransfer } from '../../shared/types';
import { pendingTransferCount, transferRows, parcels, parcelPacking } from './timeline';

const file: ContentTransfer = {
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
const image: ContentTransfer = {
  ...file,
  at: 30,
  key: 'picture',
  kind: 'Image',
  names: ['image.png'],
  incoming: false,
  stage: 'Sending',
};

it('excludes sent and received text even when awaiting a receipt', () => {
  const state = createSeed();
  state.activities = [
    ...state.activities,
    { id: 'text', kind: 'sent', title: 'sample', sourceNoobId: null, at: 50, state: 'pending' },
  ];
  expect(transferRows(state.contentTransfers, 'all')).toEqual([]);
  expect(pendingTransferCount(state)).toBe(0);
  state.contentTransfers = [file, image];
  expect(pendingTransferCount(state)).toBe(1);
  expect(transferRows(state.contentTransfers, 'all')).toEqual([image, file]);
});

it('filters images and files by direction without reordering the source snapshot', () => {
  const tasks = [file, image];
  expect(transferRows(tasks, 'all')).toEqual([image, file]);
  expect(transferRows(tasks, 'sending')).toEqual([image]);
  expect(transferRows(tasks, 'receiving')).toEqual([file]);
  expect(tasks).toEqual([file, image]);
});

it('keeps peer receipts together without colliding with inbound ids or a second batch', () => {
  const peer = { ...image, peer: 'b', key: 'peer-b' };
  const later = { ...image, key: 'later', at: 50, id: { ...image.id, sequence: '2' } };
  const tasks = [image, file, later, peer];
  expect(parcels(tasks, 'all').map(([, group]) => group)).toEqual([[later], [image, peer], [file]]);
  expect(parcels(tasks, 'receiving').map(([, group]) => group)).toEqual([[file]]);
  expect(tasks).toEqual([image, file, later, peer]);
});

it('reports a shared pack once, even if a peer is cancelled or the first file is empty', () => {
  const task: ContentTransfer = {
    ...file,
    incoming: false,
    stage: 'Preparing',
    packing: { files: 0, bytes: 0 },
  };
  const cancelled: ContentTransfer = { ...task, stage: 'Cancelled' };
  expect(parcelPacking([task])).toEqual({ files: 0, bytes: 0 });
  const packing = { files: 12, bytes: 9000 };
  expect(parcelPacking([cancelled, { ...task, packing }, { ...task, packing }])).toEqual(packing);
  expect(parcelPacking([cancelled, { ...task, stage: 'Sending' }])).toBeUndefined();
  expect(parcelPacking([{ ...task, packing: null, names: ['existing.zip'] }])).toBeUndefined();
});
