import { useI18n } from '../../shared/i18n/react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { clockTime } from '../../shared/ui/text';
import { useMailbox } from '../mailbox';
import { activityKey, Postmark } from '../transfers';
import { latestTransfer, transferResult } from './status';

export function DeliveryStamp({ onTransfers }: { onTransfers: (key?: string) => void }) {
  const { t } = useI18n();
  const { anchor } = useMailbox();
  const latest = useSnapshot((s) => latestTransfer(s) ?? null);
  const hasRow = useSnapshot(
    (s) => !latest?.contentTask || s.contentTransfers.some((row) => row.key === latest.contentTask),
  );
  const result = latest ? transferResult(latest) : t('common:transfers');
  const key = latest && activityKey(latest);
  const label = latest
    ? t('home:resultLabel', { summary: clockTime(latest.at) + ' · ' + result })
    : result;
  return (
    <button
      type="button"
      className="delivery-stamp"
      title={latest ? t('home:recentResult', { result }) : result}
      aria-label={label}
      onClick={() => onTransfers(key && hasRow ? key : undefined)}
    >
      <span className="stamp-print" aria-hidden="true">
        <span />
      </span>
      {latest && key && (
        <span
          className="stamp-ink"
          data-in-hand={anchor?.id === latest.id}
          key={key + latest.state}
        >
          <svg viewBox="0 0 100 36" aria-hidden="true" fill="none">
            <path d="M1 7c16-11 28 11 43 0s30 11 45 0M5 18c15-11 27 11 42 0s30 11 45 0M3 29c15-11 27 11 42 0s30 11 45 0" />
          </svg>
          <Postmark
            transferKey={key}
            incoming={latest.kind === 'received'}
            at={latest.at}
            state={latest.state}
          />
        </span>
      )}
    </button>
  );
}
