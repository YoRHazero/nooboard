import type { ActivityState } from '../../shared/types';
import { clockTime } from '../../shared/ui/text';
import { ArrowDownLeft, ArrowUpRight, Clock3, CircleAlert } from 'lucide-react';

export function TransferSignal({
  transferKey,
  state,
  incoming,
  at,
}: {
  transferKey: string;
  state: ActivityState;
  incoming: boolean;
  at: number;
}) {
  const Icon =
    state === 'pending'
      ? Clock3
      : state === 'unconfirmed' || state === 'rejected'
        ? CircleAlert
        : incoming
          ? ArrowDownLeft
          : ArrowUpRight;
  return (
    <span
      aria-hidden="true"
      className="transfer-signal"
      data-state={state}
      style={{ viewTransitionName: CSS.escape('signal-' + transferKey) }}
    >
      <Icon size={15} strokeWidth={2.5} />
      {clockTime(at)}
    </span>
  );
}
