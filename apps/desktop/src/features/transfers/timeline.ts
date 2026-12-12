import type { Activity, ContentTransfer } from '../../shared/types';

export type DirectionFilter = 'all' | 'sending' | 'receiving';
export const activityKey = (activity: Activity) => activity.contentTask ?? `text:${activity.id}`;

// One row per content task, even when the activity stream has both start and finish events.
// Text batches keep their per-device receipts and aren't present in contentTransfers.
export function transferRows(
  tasks: readonly ContentTransfer[],
  activities: readonly Activity[],
  filter: DirectionFilter,
) {
  const content = tasks.map((task) => ({
    key: task.key,
    at: task.at,
    incoming: task.incoming,
    task,
  }));
  const messages = activities
    .filter((a) => a.kind !== 'copied' && !a.contentTask)
    .map((activity) => ({
      key: activityKey(activity),
      at: activity.at,
      incoming: activity.kind === 'received',
      activity,
    }));
  return [...content, ...messages]
    .filter((row) => filter === 'all' || row.incoming === (filter === 'receiving'))
    .sort((a, b) => b.at - a.at);
}

export function recentTransfers(activities: readonly Activity[]) {
  const seen = new Set<string>();
  return activities.filter((activity) => {
    const key = activityKey(activity);
    if (activity.kind === 'copied' || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}
