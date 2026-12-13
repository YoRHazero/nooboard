import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useI18n } from '../../shared/i18n/react';
import { useState, type ReactNode } from 'react';
import { ArrowDownLeft, ArrowUpRight, Clipboard } from 'lucide-react';
import type { Activity } from '../../shared/types';
import { activityKey, batchSummary } from '../transfers/index';
import { shortNoobId } from '../devices/index';
import { motion } from 'motion/react';
import { clockTime, fullTime } from '../../shared/ui/text';
import { TransferDialog } from '../transfers/index';
import { contentStageLabel } from '../transfers/index';

export function ActivityList({
  activities,
  grouped,
  journal = false,
  receipt,
  onTransfers,
}: {
  activities: readonly Activity[];
  grouped: boolean;
  journal?: boolean;
  receipt?: { id: string; node: ReactNode };
  onTransfers: (key?: string) => void;
}) {
  const { t } = useI18n();
  const types = {
    copied: { icon: Clipboard, label: t('common:copy') },
    sent: { icon: ArrowUpRight, label: t('common:send') },
    received: { icon: ArrowDownLeft, label: t('common:receive') },
  };
  const latest = useSnapshot((s) => s.activities);
  const peers = useSnapshot((s) => s.peers);
  const tasks = useSnapshot((s) => s.contentTransfers);
  const taskKeys = new Set(tasks.map((task) => task.key));
  const liveIds = new Set(latest.map((row) => row.id));
  const [selected, setSelected] = useState<Activity | null>(null);
  const detail = selected && (latest.find((a) => a.id === selected.id) ?? selected);
  return (
    <section className="mailbox-events" aria-label={t('home:activity')}>
      {!journal && (
        <header className="mailbox-section-heading">
          <h3>{grouped ? t('home:batchActivity') : t('home:recentActivity')}</h3>
          {grouped && <span>{t('common:items', { count: activities.length })}</span>}
        </header>
      )}
      {activities.length ? (
        <ul className="mailbox-activity-list" tabIndex={0} aria-label={t('home:activityList')}>
          {activities.map((activity) => {
            const canNavigate = activity.contentTask
              ? taskKeys.has(activity.contentTask)
              : journal && activity.kind !== 'copied' && liveIds.has(activity.id);
            const hasDetails = activity.kind === 'sent' && !activity.contentTask;
            const type = types[activity.kind];
            const Icon = type.icon;
            const label = activity.contentTask
              ? activity.contentNode === 'started'
                ? t('transfers:nodeStarted')
                : contentStageLabel(activity.contentStage ?? 'Unconfirmed')
              : activity.kind === 'sent'
                ? batchSummary(activity)
                : activity.kind === 'copied'
                  ? t('common:copied')
                  : t('common:received');
            const title = activity.title || t('common:blankText');
            const summary =
              activity.kind === 'sent' && !activity.contentTask
                ? t('home:sendSummary', { count: activity.targets?.length ?? 0, summary: title })
                : activity.sourceName
                  ? `${activity.sourceName} · ${title}`
                  : title;
            const source = activity.sourceNoobId
              ? ` · ${shortNoobId(activity.sourceNoobId, peers)}`
              : '';
            return (
              <motion.li
                layout="position"
                initial={journal ? { y: -6, opacity: 0.3 } : false}
                animate={{ y: 0, opacity: 1 }}
                transition={{ duration: 0.2 }}
                key={activity.id}
                className="mailbox-activity"
                title={`${type.label} · ${summary}${source}\n${label} · ${fullTime(activity.at)}`}
              >
                <span
                  className={`mailbox-activity__type is-${activity.kind}`}
                  role="img"
                  aria-label={type.label}
                >
                  <Icon size={15} />
                </span>
                {canNavigate || hasDetails ? (
                  <button
                    className="mailbox-activity__summary"
                    onClick={(e) => {
                      if (!canNavigate) {
                        setSelected(activity);
                        return;
                      }
                      const row = e.currentTarget.closest('li');
                      if (row) row.style.viewTransitionName = 'transfer-task';
                      onTransfers(activityKey(activity));
                    }}
                    aria-label={t('home:resultLabel', { summary })}
                  >
                    {journal ? title : summary}
                  </button>
                ) : (
                  <span className="mailbox-activity__summary">{journal ? title : summary}</span>
                )}
                {journal && (
                  <span className="journal-peer">
                    {activity.targets?.map((p) => p.deviceName).join(', ') ||
                      activity.sourceName ||
                      t('common:thisDevice')}
                  </span>
                )}
                <span className={`mailbox-activity__state is-${activity.state}`}>{label}</span>
                {journal &&
                  (canNavigate && receipt?.id === activity.id ? (
                    receipt.node
                  ) : (
                    <time>{clockTime(activity.at)}</time>
                  ))}
              </motion.li>
            );
          })}
        </ul>
      ) : (
        <p className="field-note">{t('home:noActivity')}</p>
      )}
      {detail && <TransferDialog activity={detail} onClose={() => setSelected(null)} />}
    </section>
  );
}
