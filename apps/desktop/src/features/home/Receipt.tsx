import { useI18n } from '../../shared/i18n/react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { clockTime } from '../../shared/ui/text';
import { useMailbox } from '../mailbox';
import { activityKey, TransferSignal } from '../transfers';
import { latestTransfer, transferResult } from './status';

export function Receipt({ onTransfers }: { onTransfers: (key?: string) => void }) {
  const { t } = useI18n();
  const { anchor } = useMailbox();
  const latest = useSnapshot((s) => latestTransfer(s) ?? null);
  const hasRow = useSnapshot(
    (s) => !latest?.contentTask || s.contentTransfers.some((row) => row.key === latest.contentTask),
  );
  if (!latest || !hasRow) return null;
  const key = activityKey(latest);
  const result = transferResult(latest);
  const label = t('home:resultLabel', { summary: clockTime(latest.at) + ' · ' + result });
  return (
    <button
      type="button"
      className="recent-receipt"
      data-in-hand={anchor?.id === latest.id}
      title={t('home:recentResult', { result })}
      aria-label={label}
      onClick={() => onTransfers(key)}
    >
      <TransferSignal
        key={key + latest.state}
        transferKey={key}
        incoming={latest.kind === 'received'}
        at={latest.at}
        state={latest.state}
      />
    </button>
  );
}
