import { useI18n } from '../../shared/i18n/react';
import type { Activity } from '../../shared/types';
import { clockTime } from '../../shared/ui/text';
import { useMailbox } from '../mailbox';
import { activityKey, TransferSignal } from '../transfers';
import { transferResult } from './status';

export function Receipt({
  latest,
  onTransfers,
}: {
  latest: Activity;
  onTransfers: (key?: string) => void;
}) {
  const { t } = useI18n();
  const { anchor } = useMailbox();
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
