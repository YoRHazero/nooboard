import { useState } from 'react';
import { ArrowUpRight, ChevronUp } from 'lucide-react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import { ActivityList, useMailbox } from '../mailbox';
import { recentTransfers } from '../transfers';
import { Receipt } from './Receipt';
import { latestTransfer } from './status';
import { ClipboardPanel } from './ClipboardPanel';

export function Desk({
  onDevices,
  onTransfers,
}: {
  onDevices(): void;
  onTransfers(key?: string): void;
}) {
  const { t } = useI18n();
  const { batch, inbox } = useMailbox();
  const activities = useSnapshot((s) => s.activities);
  const latest = useSnapshot((s) => latestTransfer(s) ?? null);
  const [expanded, setExpanded] = useState(false);
  const recent = recentTransfers(activities);
  const retained = batch.filter((item) => !activities.some((row) => row.id === item.id));
  const rows = expanded ? [...activities, ...retained] : recent.slice(0, 3);
  return (
    <div className="desk">
      <ClipboardPanel inline onDevices={onDevices} />
      <div className="journal">
        <header>
          <h2>{expanded ? t('home:allActivity') : t('home:recent')}</h2>
          <div className="button-row">
            {activities.length > rows.length || expanded || batch.length > 0 ? (
              <button
                className="text-button"
                aria-expanded={expanded}
                onClick={() => {
                  if (expanded) inbox.getState().acknowledge();
                  setExpanded(!expanded);
                }}
              >
                {expanded ? t('common:back') : t('home:allActivity')}
                {expanded ? <ChevronUp size={14} /> : batch.length || null}
              </button>
            ) : null}
            <button className="text-button" onClick={() => onTransfers()}>
              {t('common:transfers')}
              <ArrowUpRight size={14} />
            </button>
          </div>
        </header>
        <ActivityList
          activities={rows}
          grouped={false}
          journal
          onTransfers={onTransfers}
          receipt={
            latest
              ? { id: latest.id, node: <Receipt latest={latest} onTransfers={onTransfers} /> }
              : undefined
          }
        />
      </div>
    </div>
  );
}
