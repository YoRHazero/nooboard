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
import { useRef, useState } from 'react';
import { ArrowDownLeft, Copy, FileText, History, Search, Trash2, X } from 'lucide-react';
import type { EntryId, HistoryQuery } from '../../shared/types';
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
  const item = rows.find((row) => row.id === selected) ?? rows[0];
  return (
    <section className="history-page" ref={panel}>
      <div className="history-toolbar">
        <label className="search-field">
          <Search size={17} />
          <input
            autoFocus
            aria-label={t('history:searchLabel')}
            placeholder={t('history:searchPlaceholder')}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
          {search && (
            <IconButton label={t('history:clearSearch')} onClick={() => setSearch('')}>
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
              onClick={() => setSource(value as HistoryQuery['source'])}
            >
              {label}
            </button>
          ))}
        </ChoiceRail>
        <span className="small muted">
          {loading
            ? t('common:loading')
            : t(hasMore ? 'history:recordCountMore' : 'history:recordCount', {
                count: rows.length,
              })}
        </span>
      </div>
      {error && (
        <div className="error-banner" role="alert">
          <span>{errorText(error)}</span>
          <Button onClick={retry}>{t('common:retry')}</Button>
        </div>
      )}
      <div className="history-workspace">
        <motion.div layoutScroll className="history-index" aria-label={t('history:entries')}>
          {rows.map((row) => (
            <button
              key={row.id}
              onKeyDown={(e) => {
                if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
                e.preventDefault();
                const next =
                  e.key === 'ArrowUp'
                    ? e.currentTarget.previousElementSibling
                    : e.currentTarget.nextElementSibling;
                if (next instanceof HTMLButtonElement && next.classList.contains('history-row')) {
                  next.focus();
                  next.click();
                }
              }}
              className={`history-row ${item?.id === row.id ? 'is-selected' : ''}`}
              aria-pressed={item?.id === row.id}
              onClick={() => {
                setSelected(row.id);
              }}
            >
              {item?.id === row.id && !reduced && (
                <motion.span
                  className="history-row__selection"
                  aria-hidden="true"
                  layoutId="history-selection"
                  transition={{ type: 'spring', stiffness: 520, damping: 40 }}
                />
              )}
              <span className="history-row__icon">
                {row.source === 'remote' ? <ArrowDownLeft size={17} /> : <FileText size={17} />}
              </span>
              <span className="history-row__content">
                <strong>{firstLine(row.text)}</strong>
                <span>{row.text.replaceAll('\n', ' ')}</span>
                <small>
                  {row.source === 'remote' ? t('history:peer') : t('history:local')}
                  <span>·</span>
                  {clockTime(row.copiedAt)}
                </small>
              </span>
            </button>
          ))}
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
        <motion.article
          layoutId={reduced ? undefined : 'clipboard-sheet'}
          layoutDependency="history"
          transition={{ layout: { duration: 0.46, ease: [0.25, 0.75, 0.2, 1] } }}
          className="history-detail"
        >
          {item ? (
            <>
              <div className="history-detail__meta">
                <span>
                  {item.source === 'remote' ? t('history:receivedText') : t('history:localCopy')}
                </span>
                <time>{fullTime(item.copiedAt)}</time>
              </div>
              <pre key={item.id}>{item.text}</pre>
              <footer>
                <span className="small muted">
                  {t('common:characters', { count: characterCount(item.text) })}
                  {current.text === item.text ? ` · ${t('home:currentClipboard')}` : ''}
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
                    onClick={() =>
                      execute(async () => {
                        await copyHistoryMutation.mutateAsync([item.id]);
                        if (panel.current?.isConnected) onCopied();
                      })
                    }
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
                loading
                  ? t('history:loading')
                  : search
                    ? t('history:noResults')
                    : t('history:empty')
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
        </motion.article>
      </div>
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
