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
