import { useEffect, useState } from 'react';
import { ArrowUpRight, ChevronRight } from 'lucide-react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import type { Activity } from '../../shared/types';
import { latestTransfer, transferResult } from './status';

// A fresh result is useful even if the bird is asleep, busy or disabled.
// Never replay past completions just because the desk was mounted again.
export function useReceipt(openId?: string) {
  const latest = useSnapshot((s) => latestTransfer(s) ?? null);
  const id = latest?.id;
  const state = latest?.state;
  const [seen, setSeen] = useState(state === 'pending' ? undefined : id);
  useEffect(() => {
    if (!id || id === seen || id === openId || state !== 'applied') return;
    const timer = setTimeout(() => setSeen(id), 2800);
    return () => clearTimeout(timer);
  }, [id, state, seen, openId]);
  return id === seen ? null : latest;
}

export function Receipt({
  latest,
  onDelivery,
  onTransfers,
}: {
  latest: Activity;
  onDelivery(activity: Activity): void;
  onTransfers(key: string): void;
}) {
  const { t } = useI18n();
  const result = transferResult(latest);
  const task = latest.contentTask;
  if (!task && latest.kind !== 'sent') return <span className="desk-receipt">{result}</span>;
  return (
    <button
      type="button"
      className="desk-receipt"
      data-state={latest.state}
      aria-label={
        task
          ? t('home:resultLabel', { summary: result })
          : `${t('transfers:deliveryList')} · ${result}`
      }
      aria-haspopup={task ? undefined : 'dialog'}
      onClick={() => (task ? onTransfers(task) : onDelivery(latest))}
    >
      <span>{result}</span>
      {task ? <ArrowUpRight size={13} /> : <ChevronRight size={13} />}
    </button>
  );
}
