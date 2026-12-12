import type { ActivityState } from '../../shared/types';
import { clockTime } from '../../shared/ui/text';

interface PostmarkProps {
  transferKey: string;
  state: ActivityState;
  incoming: boolean;
  at: number;
}

/** The same impression travels from the postcard to its matching transfer row. */
export function Postmark({ transferKey, state, incoming, at }: PostmarkProps) {
  return (
    <svg
      viewBox="0 0 74 74"
      className="ink-mark"
      data-state={state}
      fill="none"
      aria-hidden="true"
      style={{ viewTransitionName: CSS.escape('postmark-' + transferKey) }}
    >
      <circle cx="37" cy="37" r="33" />
      <circle cx="37" cy="37" r="27" />
      <path d="M22 27h30M22 47h30" />
      <g transform={incoming ? 'translate(37 19) rotate(180)' : 'translate(37 19)'}>
        <path d="M-9 0H9m-4-4 4 4-4 4" />
      </g>
      <text x="37" y="42" textAnchor="middle">
        {clockTime(at)}
      </text>
      <text x="37" y="57" textAnchor="middle" className="stamp-brand">
        NB
      </text>
    </svg>
  );
}
