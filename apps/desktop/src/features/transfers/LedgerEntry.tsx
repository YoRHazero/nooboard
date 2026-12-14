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
import { parcelPacking, taskPacking } from './timeline';
import { useCancelTransferMutation } from './queries/useCancelTransferMutation';
import { useCopyReceivedMutation } from './queries/useCopyReceivedMutation';

function PackingParcel() {
  return (
    <svg className="packing-parcel" viewBox="0 0 36 36" width="34" height="34" aria-hidden="true">
      <path fill="#bf7d3e" d="M4 13h28v14a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3z" />
      <path fill="#edb66d" d="M4 16h28v10a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z" />
      <rect x="2" y="10" width="32" height="7" rx="2" fill="#ffd28d" />
      <path stroke="#28664e" strokeWidth="3" d="M17 10v20M4 21h28" />
      <path
        className="packing-bow"
        fill="none"
        stroke="#327556"
        strokeWidth="2.5"
        strokeLinecap="round"
        d="M17 10C6 11 5 2 11 4Q14 5 17 10C28 11 29 2 23 4Q20 5 17 10L12 15M17 10l6 5"
      />
    </svg>
  );
}

function TaskStatus({ task }: { task: ContentTransfer }) {
  const { t } = useI18n();
  const copy = useCopyReceivedMutation();
  const cancel = useCancelTransferMutation();
  const pending = contentPending(task.stage);
  return (
    <div className="entry-actions">
      <span className="entry-status" data-stage={task.stage} role="status">
        {task.stage === 'Completed' && <Check size={13} />}
        {taskPacking(task) ? t('transfers:packing') : contentStageLabel(task.stage)}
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
  const packing = parcelPacking(tasks);
  const pending = tasks.some((task) => contentPending(task.stage));
  const completed = tasks.filter((task) => task.stage === 'Completed').length;
  const done = tasks.reduce((n, task) => n + task.completedBytes, 0);
  // A peer cancelled before packing finished may never learn the parcel size.
  const parcelSize = tasks.find((task) => task.totalBytes > 0)?.totalBytes;
  const bytes = tasks.reduce((n, task) => n + task.totalBytes, 0);
  const Direction = first.incoming ? ArrowDownLeft : ArrowUpRight;
  const label = (row: ContentTransfer) => row.deviceName + ' · ' + shortNoobId(row.peer, peers);
  const attachments = first.savedPaths.length ? first.savedPaths : first.names;
  const error = contentErrorLabel(first);
  const sameFailure = !!first.error && tasks.every((task) => task.error === first.error);
  function batchStatus() {
    if (packing) return { stage: 'Preparing', text: t('transfers:packing') };
    if (tasks.every((task) => task.stage === 'Cancelled'))
      return { stage: 'Cancelled', text: t('transfers:stageCancelled') };
    if (!pending && completed !== tasks.length)
      return {
        stage: 'Failed',
        text: t(sameFailure ? 'transfers:stageFailed' : 'transfers:someFailed'),
      };
    return {
      stage: pending ? 'Sending' : 'Completed',
      text: t('transfers:devicesResult', { done: completed, total: tasks.length }),
    };
  }
  const status = batch ? batchStatus() : undefined;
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
            {packing ? (
              <PackingParcel />
            ) : image && first.thumbnail ? (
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
              {parcelSize !== undefined && <span>{byteLabel(parcelSize)}</span>}
            </span>
          </span>
        </button>
        {status ? (
          <button
            type="button"
            className="entry-status"
            data-stage={status.stage}
            aria-expanded={expanded}
            aria-controls={id}
            onClick={() => expand(!expanded)}
          >
            {status.stage === 'Completed' && <Check size={13} />}
            {status.text}
          </button>
        ) : (
          <TaskStatus task={first} />
        )}
      </div>
      {packing ? (
        <div className="entry-progress packing-progress">
          <span>
            {packing.files
              ? t('transfers:packingRead', { count: packing.files, size: byteLabel(packing.bytes) })
              : packing.bytes
                ? t('transfers:packingBytes', { size: byteLabel(packing.bytes) })
                : t('transfers:packingStart')}
          </span>
        </div>
      ) : (
        pending && (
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
        )
      )}
      {sameFailure && error && <p className="entry-error">{error}</p>}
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
              {contentPending(task.stage) && !task.packing && (
                <progress
                  aria-label={task.deviceName}
                  max={task.totalBytes || 1}
                  value={task.totalBytes ? task.completedBytes : undefined}
                />
              )}
              {!sameFailure && task.error && (
                <p className="entry-error">{contentErrorLabel(task)}</p>
              )}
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
