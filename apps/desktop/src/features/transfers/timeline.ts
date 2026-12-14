import { contentPending, type ContentTransfer, type DesktopSnapshot } from '../../shared/types';

export type DirectionFilter = 'all' | 'sending' | 'receiving';

// Only image and file jobs belong in Transfers. Text acknowledgements live on the clipboard.
export function pendingTransferCount({
  contentTransfers,
}: Pick<DesktopSnapshot, 'contentTransfers'>) {
  return contentTransfers.filter((task) => contentPending(task.stage)).length;
}

export function transferRows(tasks: readonly ContentTransfer[], filter: DirectionFilter) {
  return tasks
    .filter((task) => filter === 'all' || task.incoming === (filter === 'receiving'))
    .sort((a, b) => b.at - a.at);
}

export function taskPacking(task: ContentTransfer) {
  return !task.incoming && task.stage === 'Preparing' ? task.packing : undefined;
}

// All destinations share a single source read. One peer can be offline or
// cancelled while another still needs the archive.
export function parcelPacking(tasks: readonly ContentTransfer[]) {
  return tasks.find(taskPacking)?.packing;
}

/** One outbound selection can fan out to several peers. Inbound ids are scoped to a sender. */
export function parcels(tasks: readonly ContentTransfer[], filter: DirectionFilter) {
  const groups = new Map<string, ContentTransfer[]>();
  for (const task of transferRows(tasks, filter)) {
    const key = task.incoming ? task.key : JSON.stringify([task.id.session, task.id.sequence]);
    const group = groups.get(key);
    if (group) group.push(task);
    else groups.set(key, [task]);
  }
  return [...groups.entries()];
}
