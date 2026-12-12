import { ChoiceRail } from '../../shared/ui/ChoiceRail';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { useCopyReceivedMutation } from './queries/useCopyReceivedMutation';
import { useCancelTransferMutation } from './queries/useCancelTransferMutation';
import { useSelectReceiveDirectoryMutation } from './queries/useSelectReceiveDirectoryMutation';
import { useSelectFilesMutation } from './queries/useSelectFilesMutation';
import { useEffect, useRef, useState } from 'react';
import { motion } from 'motion/react';
import {
  Type,
  ChevronRight,
  ArrowDownLeft,
  ArrowUpRight,
  Copy,
  File,
  FolderOpen,
  Image,
  X,
} from 'lucide-react';
import { useI18n } from '../../shared/i18n/react';
import { canSend, shortNoobId } from '../devices/index';
import { byteLabel } from './content';
import { contentCancellable } from './content';
import { contentErrorLabel } from './content';
import { contentPending } from './content';
import { contentStageLabel } from './content';
import { Button } from '../../shared/ui/controls';
import { fullTime } from '../../shared/ui/text';
import { transferRows, type DirectionFilter } from './timeline';
import { TransferDialog } from './TransferDialog';
import { batchSummary } from './deliveries';
import { contentActivityState } from '../../shared/types';
import { TransferSignal } from './TransferSignal';
import { TargetPicker } from './TargetPicker';

export function TransfersPanel({ focusKey }: { focusKey?: string }) {
  const selectFilesMutation = useSelectFilesMutation();
  const selectReceiveDirectoryMutation = useSelectReceiveDirectoryMutation();
  const cancelTransferMutation = useCancelTransferMutation();
  const copyReceivedMutation = useCopyReceivedMutation();

  const { t } = useI18n();
  const activities = useSnapshot((s) => s.activities);
  const [details, setDetails] = useState<string | null>(null);
  const detail = activities.find((a) => a.id === details);
  const contentTransfers = useSnapshot((s) => s.contentTransfers);
  const settings = useSnapshot((s) => s.settings);
  const peers = useSnapshot((s) => s.peers);
  const manualTargets = useSnapshot((s) => s.manualTargets);
  const { execute } = useActionFeedback([
    selectFilesMutation,
    selectReceiveDirectoryMutation,
    cancelTransferMutation,
    copyReceivedMutation,
  ]);
  const [choosing, setChoosing] = useState(false);
  const [filter, setFilter] = useState<DirectionFilter>('all');
  const list = useRef<HTMLUListElement>(null);
  const available = peers.some((p) => manualTargets.includes(p.noobId) && canSend(p));
  useEffect(() => {
    if (focusKey) {
      setFilter('all');
      const frame = requestAnimationFrame(() => {
        const row = Array.from(list.current?.children ?? []).find(
          (el) => (el as HTMLElement).dataset.key === focusKey,
        ) as HTMLElement | undefined;
        row?.scrollIntoView({ block: 'center' });
        row?.focus();
      });
      return () => cancelAnimationFrame(frame);
    }
  }, [focusKey]);
  const rows = transferRows(contentTransfers, activities, filter);
  return (
    <div className="transfers-page">
      <div className="transfers-toolbar">
        <p className="field-note">{t('transfers:manualOnly')}</p>
        <div className="transfers-actions">
          <Button variant="quiet" disabled={!peers.length} onClick={() => setChoosing(true)}>
            {t('home:sendTo', { count: manualTargets.length })}
          </Button>
          <Button
            variant="primary"
            disabled={!available || settings.paused}
            onClick={() => execute(() => selectFilesMutation.mutateAsync(manualTargets))}
          >
            <FolderOpen size={16} />
            {t('transfers:chooseFiles')}
          </Button>
        </div>
      </div>
      <div className="transfer-directory">
        <FolderOpen size={16} />
        <div>
          <span>{t('transfers:receiveDirectory')}</span>
          <p title={settings.receiveDirectory ?? undefined}>
            {settings.receiveDirectory || t('transfers:noDirectory')}
          </p>
        </div>
        <button
          className="text-button"
          onClick={() => execute(() => selectReceiveDirectoryMutation.mutateAsync([]))}
        >
          {t('transfers:changeDirectory')}
        </button>
      </div>
      <ChoiceRail className="transfer-filter segmented" label={t('transfers:filter')}>
        {(['all', 'sending', 'receiving'] as const).map((value) => (
          <button key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}>
            {t(`transfers:filter${value}`)}
          </button>
        ))}
      </ChoiceRail>
      <ul className="content-transfers" ref={list} aria-label={t('common:transfers')}>
        {rows.map((row) => {
          const focused = focusKey === row.key;
          const mark = focused && (
            <TransferSignal
              transferKey={row.key}
              incoming={row.incoming}
              at={row.at}
              state={'activity' in row ? row.activity.state : contentActivityState(row.task.stage)}
            />
          );
          const Direction = row.incoming ? ArrowDownLeft : ArrowUpRight;
          const props = {
            'data-key': row.key,
            tabIndex: -1,
            className: `content-transfer ${focused ? 'is-focused' : ''}`,
            style: { viewTransitionName: focused ? 'transfer-task' : undefined },
          };
          if ('activity' in row) {
            const { activity } = row;
            const devices =
              activity.targets
                ?.map((p) => `${p.deviceName} · ${shortNoobId(p.noobId, peers)}`)
                .join(', ') || activity.sourceName;
            return (
              <motion.li layout="position" key={row.key} {...props}>
                <span className="content-transfer__icon">{mark || <Type size={20} />}</span>
                <div className="content-transfer__body">
                  <div className="content-transfer__heading">
                    <strong title={activity.title}>
                      {activity.title || t('common:blankText')}
                    </strong>
                    <span className={`content-transfer__state is-${activity.state}`}>
                      {row.incoming ? t('common:received') : batchSummary(activity)}
                    </span>
                  </div>
                  <div className="content-transfer__meta">
                    <Direction size={14} />
                    <span>{devices}</span>
                    <time>{fullTime(row.at)}</time>
                  </div>
                </div>
                {!row.incoming && (
                  <Button variant="quiet" onClick={() => setDetails(activity.id)}>
                    {t('transfers:deliveryList')}
                    <ChevronRight size={14} />
                  </Button>
                )}
              </motion.li>
            );
          }
          const { task } = row;
          const pending = contentPending(task.stage);
          const done = task.completedBytes;
          const Icon = task.kind === 'Image' ? Image : File;
          const error = contentErrorLabel(task);
          return (
            <motion.li layout="position" key={row.key} {...props}>
              <span className="content-transfer__icon">
                {mark || <Icon size={23} strokeWidth={1.4} />}
              </span>
              <div className="content-transfer__body">
                <div className="content-transfer__heading">
                  {focused && <Icon size={15} />}
                  <strong title={task.names.join(', ')}>
                    {task.kind === 'Image'
                      ? t('transfers:image')
                      : task.names[0] || t('transfers:files')}
                    {task.names.length > 1 && (
                      <span> {t('transfers:moreFiles', { count: task.names.length - 1 })}</span>
                    )}
                  </strong>
                  <span className={`content-transfer__state is-${task.stage}`} role="status">
                    {contentStageLabel(task.stage)}
                  </span>
                </div>
                <div className="content-transfer__meta">
                  <Direction size={13} />
                  <span>
                    {task.deviceName} · {shortNoobId(task.peer, peers)}
                  </span>
                  <time>{fullTime(task.at)}</time>
                </div>
                {pending && (
                  <div className="content-transfer__progress">
                    <progress
                      aria-label={t('transfers:progressLabel', {
                        name: task.names[0] || t('transfers:image'),
                      })}
                      max={task.totalBytes || 1}
                      value={task.totalBytes ? done : undefined}
                    />
                    <span>
                      {byteLabel(done)} / {byteLabel(task.totalBytes)}
                    </span>
                  </div>
                )}
                {!pending && <p className="content-transfer__size">{byteLabel(task.totalBytes)}</p>}
                {error && (
                  <p className={`field-note ${task.stage === 'Failed' ? 'transfer-error' : ''}`}>
                    {error}
                  </p>
                )}
                {(task.savedPaths.length > 0 || task.names.length > 1) && (
                  <details className="content-transfer__files">
                    <summary>
                      {task.savedPaths.length
                        ? t('transfers:savedFiles')
                        : t('transfers:fileList', { count: task.names.length })}
                    </summary>
                    <ul>
                      {(task.savedPaths.length ? task.savedPaths : task.names).map(
                        (name, index) => (
                          <li key={index}>{name}</li>
                        ),
                      )}
                    </ul>
                  </details>
                )}
              </div>
              <div className="content-transfer__actions">
                {contentCancellable(task.stage) && (
                  <Button
                    variant="quiet"
                    onClick={() => execute(() => cancelTransferMutation.mutateAsync([task.key]))}
                  >
                    <X size={14} />
                    {t('common:cancel')}
                  </Button>
                )}
                {task.incoming && task.savedPaths.length > 0 && !pending && (
                  <Button
                    variant="quiet"
                    onClick={() => execute(() => copyReceivedMutation.mutateAsync([task.key]))}
                  >
                    <Copy size={14} />
                    {t('transfers:copyAgain')}
                  </Button>
                )}
              </div>
            </motion.li>
          );
        })}
      </ul>
      {!rows.length && (
        <div className="transfers-empty">
          <ArrowUpRight size={30} strokeWidth={1} />
          <p>{t('transfers:empty')}</p>
          <span>{t('transfers:emptyHelp')}</span>
        </div>
      )}
      {detail && <TransferDialog activity={detail} onClose={() => setDetails(null)} />}
      {choosing && <TargetPicker onClose={() => setChoosing(false)} />}
    </div>
  );
}
