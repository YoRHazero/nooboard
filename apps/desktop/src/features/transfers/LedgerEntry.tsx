import { useState, useEffect, useId } from 'react';
import {
  ArrowDownLeft,
  ArrowUpRight,
  Check,
  ChevronDown,
  Copy,
  File,
  Image,
  X,
} from 'lucide-react';
import { useI18n } from '../../shared/i18n/react';
import type { ContentTransfer } from '../../shared/types';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { clockTime, fullTime } from '../../shared/ui/text';
import { handleAction } from '../../shared/action-feedback';
import { shortNoobId } from '../devices';
import {
  contentCancellable,
  contentPending,
  contentErrorLabel,
  contentStageLabel,
  byteLabel,
} from './content';
import { useCancelTransferMutation } from './queries/useCancelTransferMutation';
import { useCopyReceivedMutation } from './queries/useCopyReceivedMutation';

function TaskStatus({ task }: { task: ContentTransfer }) {
  const { t } = useI18n();
  const copy = useCopyReceivedMutation();
  const cancel = useCancelTransferMutation();
  const pending = contentPending(task.stage);
  return (
    <div className="entry-actions">
      <span className="entry-status" data-stage={task.stage} role="status">
        {task.stage === 'Completed' && <Check size={13} />}
        {contentStageLabel(task.stage)}
      </span>
      {contentCancellable(task.stage) && (
        <button
          aria-label={t('common:cancel')}
          title={t('common:cancel')}
          disabled={cancel.isPending}
          onClick={() => handleAction(() => cancel.mutateAsync([task.key]))}
        >
          <X size={15} />
        </button>
      )}
      {task.incoming && !!task.savedPaths.length && !pending && (
        <button
          title={t('transfers:copyAgain')}
          aria-label={t('transfers:copyAgain')}
          disabled={copy.isPending}
          onClick={() => handleAction(() => copy.mutateAsync([task.key]))}
        >
          <Copy size={15} />
        </button>
      )}
    </div>
  );
}

export function LedgerEntry({ tasks, focusKey }: { tasks: ContentTransfer[]; focusKey?: string }) {
  const { t } = useI18n();
  const peers = useSnapshot((s) => s.peers);
  const id = useId();
  const first = tasks[0];
  const focused = tasks.some((row) => row.key === focusKey);
  const batch = tasks.length > 1;
  const [expanded, expand] = useState(batch && focused);
  useEffect(() => {
    if (focused && batch) expand(true);
  }, [focusKey, focused, batch]);
  const image = first.kind === 'Image';
  const title = image ? t('transfers:image') : first.names[0] || t('transfers:files');
  const pending = tasks.some((task) => contentPending(task.stage));
  const completed = tasks.filter((task) => task.stage === 'Completed').length;
  const done = tasks.reduce((n, task) => n + task.completedBytes, 0);
  const bytes = tasks.reduce((n, task) => n + task.totalBytes, 0);
  const Direction = first.incoming ? ArrowDownLeft : ArrowUpRight;
  const label = (row: ContentTransfer) => row.deviceName + ' · ' + shortNoobId(row.peer, peers);
  const attachments = first.savedPaths.length ? first.savedPaths : first.names;
  const error = contentErrorLabel(first);
  const status = batch
    ? completed === tasks.length
      ? 'Completed'
      : pending
        ? 'Sending'
        : 'Failed'
    : first.stage;
  return (
    <li
      className={`content-transfer ${focused ? 'is-focused' : ''}`}
      data-key={focused ? focusKey : first.key}
      tabIndex={-1}
      style={{ viewTransitionName: focused ? 'transfer-task' : undefined }}
    >
      <div className="entry-row">
        <button
          className="entry-open"
          type="button"
          aria-expanded={expanded}
          aria-controls={id}
          onClick={() => expand(!expanded)}
        >
          <span className="entry-icon" data-incoming={first.incoming}>
            {image && first.thumbnail ? (
              <img src={first.thumbnail} alt="" />
            ) : image ? (
              <Image size={21} />
            ) : (
              <File size={21} />
            )}
            <Direction size={14} />
          </span>
          <span className="entry-description">
            <span className="entry-title">
              <strong title={title}>{title}</strong>
              {first.names.length > 1 && (
                <span>{t('transfers:moreFiles', { count: first.names.length - 1 })}</span>
              )}
              <ChevronDown size={14} />
            </span>
            <span className="entry-meta">
              <span>
                {batch
                  ? t('home:sendTo', { count: tasks.length })
                  : t(first.incoming ? 'transfers:incoming' : 'transfers:outgoing', {
                      name: first.deviceName,
                    })}
              </span>
              <time title={fullTime(first.at)}>{clockTime(first.at)}</time>
              <span>{byteLabel(first.totalBytes)}</span>
            </span>
          </span>
        </button>
        {batch ? (
          <button
            type="button"
            className="entry-status"
            data-stage={status}
            aria-expanded={expanded}
            aria-controls={id}
            onClick={() => expand(!expanded)}
          >
            {status === 'Completed' && <Check size={13} />}
            {status === 'Failed'
              ? t('transfers:someFailed')
              : t('transfers:devicesResult', { done: completed, total: tasks.length })}
          </button>
        ) : (
          <TaskStatus task={first} />
        )}
      </div>
      {pending && (
        <div className="entry-progress">
          <progress
            aria-label={t('transfers:progressLabel', { name: title })}
            max={bytes || 1}
            value={bytes ? done : undefined}
          />
          <span>
            {byteLabel(done)} / {byteLabel(bytes)}
          </span>
        </div>
      )}
      {!batch && error && <p className="entry-error">{error}</p>}
      <div id={id} hidden={!expanded} className="entry-details">
        <div className="entry-summary">
          <span>{batch ? t('transfers:deliveryList') : label(first)}</span>
          <time>{fullTime(first.at)}</time>
        </div>
        {batch &&
          tasks.map((task) => (
            <div className="entry-peer" key={task.key}>
              <span>{label(task)}</span>
              <TaskStatus task={task} />
              {contentPending(task.stage) && (
                <progress
                  aria-label={task.deviceName}
                  max={task.totalBytes || 1}
                  value={task.totalBytes ? task.completedBytes : undefined}
                />
              )}
              {task.error && <p className="entry-error">{contentErrorLabel(task)}</p>}
            </div>
          ))}
        {first.savedPaths.length > 0 && <strong>{t('transfers:savedFiles')}</strong>}
        {!image && (
          <ul className="parcel-names">
            {attachments.map((name, index) => (
              <li key={index}>{name}</li>
            ))}
          </ul>
        )}
        {image && first.thumbnail && (
          <img className="entry-preview" src={first.thumbnail} alt={title} />
        )}
      </div>
    </li>
  );
}
