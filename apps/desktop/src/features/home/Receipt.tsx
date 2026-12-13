import { useEffect, useState } from 'react';
import { ArrowUpRight } from 'lucide-react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import type { Activity } from '../../shared/types';
import { activityKey } from '../transfers';
import { latestTransfer, transferResult } from './status';

// A fresh result is useful even if the bird is asleep, busy or disabled.
// Never replay past completions just because the desk was mounted again.
export function useReceipt() {
  const latest = useSnapshot((s) => latestTransfer(s) ?? null);
  const id = latest?.id;
  const state = latest?.state;
  const [seen, setSeen] = useState(state === 'pending' ? undefined : id);
  useEffect(() => {
    if (!id || id === seen || state !== 'applied') return;
    const timer = setTimeout(() => setSeen(id), 2800);
    return () => clearTimeout(timer);
  }, [id, state, seen]);
  return id === seen ? null : latest;
}

export function Receipt({
  latest,
  onTransfers,
}: {
  latest: Activity;
  onTransfers(key: string): void;
}) {
  const { t } = useI18n();
  const result = transferResult(latest);
  return (
    <button
      type="button"
      className="desk-receipt"
      data-state={latest.state}
      aria-label={t('home:resultLabel', { summary: result })}
      onClick={() => onTransfers(activityKey(latest))}
    >
      <span>{result}</span>
      <ArrowUpRight size={13} />
    </button>
  );
}
