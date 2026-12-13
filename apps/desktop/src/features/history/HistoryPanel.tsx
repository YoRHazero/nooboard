import { ChoiceRail } from '../../shared/ui/ChoiceRail';
import { motion } from 'motion/react';
import { useWorkspaceMotion } from '../settings';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { useClearHistoryMutation } from './queries/useClearHistoryMutation';
import { useCopyHistoryMutation } from './queries/useCopyHistoryMutation';
import { useDeleteHistoryMutation } from './queries/useDeleteHistoryMutation';
import { errorText } from '../../shared/i18n/errors';
import { useI18n } from '../../shared/i18n/react';
import { readingPosition, dayLabel } from './reading';
import { Fragment, useLayoutEffect, useRef, useState } from 'react';
import { ArrowDownLeft, ArrowUp, Copy, Type, History, Search, Trash2, X } from 'lucide-react';
import type { EntryId, HistoryQuery, TextItem } from '../../shared/types';
import { useHistoryQuery } from './queries/useHistoryQuery';
import { Button, EmptyState, IconButton } from '../../shared/ui/controls';
import { Dialog } from '../../shared/ui/Dialog';
import { characterCount, clockTime, firstLine, fullTime } from '../../shared/ui/text';

export function HistoryPanel({ onCopied }: { onCopied(): void }) {
  const reduced = !useWorkspaceMotion();
  const panel = useRef<HTMLElement>(null);
  const deleteHistoryMutation = useDeleteHistoryMutation();
  const copyHistoryMutation = useCopyHistoryMutation();
  const clearHistoryMutation = useClearHistoryMutation();

  const { t } = useI18n();
  const current = useSnapshot((s) => s.current);
  const settings = useSnapshot((s) => s.settings);
  const { execute } = useActionFeedback([
    deleteHistoryMutation,
    copyHistoryMutation,
    clearHistoryMutation,
  ]);
  const [search, setSearch] = useState('');
  const [source, setSource] = useState<HistoryQuery['source']>('all');
  const [selected, setSelected] = useState<EntryId | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const { rows, hasMore, loading, error, more, retry } = useHistoryQuery(search, source);
  const peers = useSnapshot((s) => s.peers);
  const list = useRef<HTMLDivElement>(null);
  const [first, setFirst] = useState<EntryId | null>(null);
  const [direction, setDirection] = useState(0);
  const { entries, added, index } = readingPosition(rows, first, selected);
  const displaced = !!selected && index < 0 && added > 0 && hasMore && !error;
  const item = displaced ? undefined : entries[Math.max(0, index)];
  const firstId = entries[0]?.id;
  useLayoutEffect(() => {
    if (displaced && !loading) {
      void more();
      return;
    }
    if (firstId && firstId !== first && !displaced) setFirst(firstId);
    if (item && item.id !== selected) setSelected(item.id);
  }, [first, selected, firstId, item?.id, displaced, loading, more]);
  function resetPosition() {
    setSelected(null);
    setFirst(null);
    setDirection(0);
    if (list.current) list.current.scrollTop = 0;
  }
  function choose(row: TextItem, i: number) {
    setDirection(Math.sign(i - index));
    setSelected(row.id);
  }
  function moveTo(i: number) {
    const row = entries[i];
    if (!row) return;
    choose(row, i);
    list.current?.querySelectorAll<HTMLButtonElement>('.history-row')[i]?.focus();
  }
  function copy(row: TextItem) {
    if (copyHistoryMutation.isPending) return;
    void execute(async () => {
      await copyHistoryMutation.mutateAsync([row.id]);
      if (panel.current?.isConnected) onCopied();
    });
  }
  const origin = (row: TextItem) =>
    row.source === 'local'
      ? t('history:localCopy')
      : (peers.find((peer) => peer.noobId === row.sourceNoobId)?.deviceName ??
        t('history:receivedText'));
  const now = new Date();
  return (
    <section className="history-page" ref={panel}>
      <aside className="history-register" aria-label={t('history:entries')}>
        <div className="history-toolbar">
          <label className="search-field">
            <Search size={17} />
            <input
              autoFocus
              aria-label={t('history:searchLabel')}
              placeholder={t('history:searchPlaceholder')}
              value={search}
              onChange={(event) => {
                resetPosition();
                setSearch(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.nativeEvent.isComposing || event.key !== 'ArrowDown') return;
                event.preventDefault();
                moveTo(Math.max(0, index));
              }}
            />
            {search && (
              <IconButton
                label={t('history:clearSearch')}
                onClick={() => {
                  resetPosition();
                  setSearch('');
                }}
              >
                <X size={14} />
              </IconButton>
            )}
          </label>
          <IconButton
            label={t('history:clear')}
            disabled={!rows.length || loading}
            onClick={() => setConfirmClear(true)}
          >
            <Trash2 size={15} />
          </IconButton>
        </div>
        <div className="history-filter">
          <ChoiceRail className="text-tabs" label={t('history:source')}>
            {[
              ['all', t('history:all')],
              ['local', t('history:localCopy')],
              ['remote', t('history:receivedText')],
            ].map(([value, label]) => (
              <button
                key={value}
                aria-pressed={source === value}
                onClick={() => {
                  if (source !== value) {
                    resetPosition();
                    setSource(value as HistoryQuery['source']);
                  }
                }}
              >
                {label}
              </button>
            ))}
          </ChoiceRail>
          {added > 0 ? (
            <button
              className="history-arrivals text-button"
              onClick={resetPosition}
              aria-label={t('history:newEntries', { count: added })}
              title={t('history:newEntries', { count: added })}
            >
              <ArrowUp size={13} />
              <span>{t('history:newEntries', { count: added })}</span>
              <strong aria-hidden="true">+{added}</strong>
            </button>
          ) : (
            <span className="small muted">
              {loading
                ? t('common:loading')
                : t(hasMore ? 'history:recordCountMore' : 'history:recordCount', {
                    count: rows.length,
                  })}
            </span>
          )}
        </div>
        {error && (
          <div className="error-banner" role="alert">
            <span>{errorText(error)}</span>
            <Button onClick={retry}>{t('common:retry')}</Button>
          </div>
        )}
        <motion.div
          ref={list}
          layoutScroll
          className="history-index"
          aria-label={t('history:entries')}
        >
          {entries.map((row, i) => {
            const date = dayLabel(row.copiedAt, now);
            const title = firstLine(row.text);
            const rest = row.text
              .trimStart()
              .slice(title.trimStart().length)
              .trimStart()
              .slice(0, 130)
              .replaceAll('\n', ' ');
            const active = item?.id === row.id;
            return (
              <Fragment key={row.id}>
                {(!i || date !== dayLabel(entries[i - 1].copiedAt, now)) && (
                  <h3 className="history-day">{date}</h3>
                )}
                <button
                  onKeyDown={(e) => {
                    if (e.nativeEvent.isComposing) return;
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      if (!e.repeat) copy(row);
                      return;
                    }
                    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
                    e.preventDefault();
                    moveTo(i + (e.key === 'ArrowUp' ? -1 : 1));
                  }}
                  className={`history-row ${active ? 'is-selected' : ''}`}
                  aria-keyshortcuts="Enter"
                  aria-pressed={active}
                  onClick={() => choose(row, i)}
                >
                  {active && !reduced && (
                    <motion.span
                      className="history-row__selection"
                      aria-hidden="true"
                      layoutId="history-selection"
                      transition={{ type: 'spring', stiffness: 475, damping: 40 }}
                    />
                  )}
                  <span className="history-row__content">
                    <strong>{title}</strong>
                    <time>{clockTime(row.copiedAt)}</time>
                    <small>
                      {row.source === 'remote' ? <ArrowDownLeft size={13} /> : <Type size={12} />}
                      <span>
                        {origin(row)}
                        {rest ? ' · ' + rest : ''}
                      </span>
                    </small>
                  </span>
                </button>
              </Fragment>
            );
          })}
          {hasMore && (
            <Button
              variant="quiet"
              className="history-more"
              disabled={loading}
              onClick={() => void more()}
            >
              {loading ? t('common:loading') : t('history:loadMore')}
            </Button>
          )}
        </motion.div>
      </aside>
      <article className="history-detail" data-turn={direction}>
        {item ? (
          <>
            <div className="history-detail__meta">
              {item.source === 'local' ? <Type size={17} /> : <ArrowDownLeft size={17} />}
              <span>{origin(item)}</span>
              <time>{fullTime(item.copiedAt)}</time>
            </div>
            <pre
              className={item.text.length > 120 ? 'is-long' : undefined}
              tabIndex={0}
              aria-label={t('home:clipboardText')}
              key={item.id}
            >
              {item.text}
            </pre>
            <footer>
              <span className="small muted">
                {t('common:characters', { count: characterCount(item.text) })}
                {current.kind === 'Text' && current.text === item.text
                  ? ` · ${t('home:currentClipboard')}`
                  : ''}
              </span>
              <div className="button-row">
                <IconButton
                  label={t('history:delete')}
                  onClick={() => execute(() => deleteHistoryMutation.mutateAsync([item.id]))}
                >
                  <Trash2 size={16} />
                </IconButton>
                <Button
                  variant="primary"
                  disabled={copyHistoryMutation.isPending}
                  onClick={() => copy(item)}
                >
                  <Copy size={16} />
                  {t('history:copyAgain')}
                </Button>
              </div>
            </footer>
          </>
        ) : (
          <EmptyState
            icon={search ? <Search size={28} /> : <History size={28} />}
            title={
              loading ? t('history:loading') : search ? t('history:noResults') : t('history:empty')
            }
          >
            {loading
              ? null
              : search
                ? t('history:searchHelp')
                : settings.history
                  ? null
                  : t('history:disabled')}
          </EmptyState>
        )}
      </article>
      {confirmClear && (
        <Dialog title={t('history:clearTitle')} onClose={() => setConfirmClear(false)}>
          <p className="dialog-copy">{t('history:clearEffect')}</p>
          <div className="dialog-actions">
            <Button onClick={() => setConfirmClear(false)}>{t('common:cancel')}</Button>
            <Button
              variant="danger"
              onClick={() =>
                execute(async () => {
                  await clearHistoryMutation.mutateAsync([]);
                  setConfirmClear(false);
                })
              }
            >
              {t('history:clear')}
            </Button>
          </div>
        </Dialog>
      )}
    </section>
  );
}
