import { useState, useEffect, useLayoutEffect, useRef } from 'react';
import {
  ChevronDown,
  BookOpen,
  FolderOpen,
  FolderInput,
  FolderCog,
  Send,
  X,
  ChevronsLeft,
  ChevronsRight,
  Upload,
} from 'lucide-react';
import { useI18n } from '../../shared/i18n/react';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { handleAction } from '../../shared/action-feedback';
import { Dialog } from '../../shared/ui/Dialog';
import { ChoiceRail } from '../../shared/ui/ChoiceRail';
import { GroveStamp } from '../../shared/ui/GroveStamp';
import { useWorkspaceMotion } from '../settings';
import { contentPending } from './content';
import { canSend } from '../devices';
import { useOpenReceiveDirectoryMutation } from './queries/useOpenReceiveDirectoryMutation';
import { useSelectReceiveDirectoryMutation } from './queries/useSelectReceiveDirectoryMutation';
import { TargetPicker } from './TargetPicker';
import { useParcel } from './useParcel';
import { parcels, type DirectionFilter } from './timeline';
import { LedgerEntry } from './LedgerEntry';

// A single visual handoff covers a burst. Task state and the tray never
// wait for this animation, and old rows do not replay when filters change.
function ParcelArrival({
  newest,
  incoming,
  visible,
}: {
  newest?: string;
  incoming: boolean;
  visible: boolean;
}) {
  const previous = useRef(newest);
  const image = useRef<HTMLImageElement>(null);
  const animate = useWorkspaceMotion();
  useLayoutEffect(() => {
    const old = previous.current;
    previous.current = newest;
    const parcel = image.current;
    if (
      !parcel ||
      !newest ||
      newest === old ||
      !visible ||
      !animate ||
      document.hidden ||
      parcel.getAnimations().length
    )
      return;
    const room = parcel.closest('.main-inner');
    const target = room?.querySelector('.entry-icon')?.getBoundingClientRect();
    const start = room
      ?.querySelector(incoming ? '.window-view' : '.kraft-parcel')
      ?.getBoundingClientRect();
    const list = room?.querySelector('.content-transfers')?.getBoundingClientRect();
    if (!start?.width || !list || !target || target.top < list.top) return;
    const x = start.x + start.width * 0.5 - target.x - target.width / 2;
    const y = start.y + start.height * 0.5 - target.y - target.height / 2;
    parcel.style.left =
      target.left + target.width / 2 - parcel.parentElement!.getBoundingClientRect().left + 'px';
    parcel.style.top =
      target.top + target.height / 2 - parcel.parentElement!.getBoundingClientRect().top + 'px';
    parcel.animate(
      [
        { transform: `translate(${x}px, ${y}px) rotate(-9deg) scale(.6)`, opacity: 0 },
        {
          transform: `translate(${x * 0.74}px, ${y * 0.75 - 27}px) rotate(6deg)`,
          opacity: 1,
          offset: 0.28,
        },
        { transform: 'rotate(-3deg) scale(.64)', opacity: 1, offset: 0.82 },
        { transform: 'scale(.25)', opacity: 0 },
      ],
      { duration: incoming ? 730 : 545, easing: 'ease-in-out' },
    );
  }, [animate, incoming, newest, visible]);
  return (
    <img
      ref={image}
      className="parcel-arrival"
      alt=""
      draggable={false}
      src="/mascot/parcel.webp"
    />
  );
}

function ReceiveFolder() {
  const { t } = useI18n();
  const directory = useSnapshot((s) => s.settings.receiveDirectory);
  const open = useOpenReceiveDirectoryMutation();
  const change = useSelectReceiveDirectoryMutation();
  const select = () => handleAction(() => change.mutateAsync([]));
  const path = directory?.split(/[\\/]/).filter(Boolean).at(-1) || directory;
  return (
    <div className="receive-folder">
      <button
        type="button"
        className="open-folder"
        onClick={directory ? () => handleAction(() => open.mutateAsync()) : select}
        title={directory || t('transfers:setFolder')}
        aria-label={directory ? t('transfers:openFolder') : t('transfers:setFolder')}
        disabled={change.isPending || open.isPending}
      >
        <FolderInput size={24} strokeWidth={1.6} />
        <span>
          <small>{t('transfers:receiveFolder')}</small>
          <strong>{path || t('transfers:setFolder')}</strong>
        </span>
      </button>
      {directory && (
        <button
          type="button"
          className="change-folder"
          onClick={select}
          disabled={change.isPending}
          aria-label={t('transfers:changeDirectory')}
          title={t('transfers:changeDirectory')}
        >
          <FolderCog size={18} />
        </button>
      )}
    </div>
  );
}

export function TransfersPanel({ focusKey }: { focusKey?: string }) {
  const { t } = useI18n();
  const tasks = useSnapshot((s) => s.contentTransfers);
  const paused = useSnapshot((s) => s.settings.paused);
  const peers = useSnapshot((s) => s.peers);
  const targets = useSnapshot((s) => s.manualTargets);
  const available = peers.some((p) => targets.includes(p.noobId) && canSend(p));
  const [choosing, setChoosing] = useState(false);
  const [review, setReview] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [filter, setFilter] = useState<DirectionFilter>('all');
  const list = useRef<HTMLUListElement>(null);
  const { selection, over, busy, choose, clear, submit } = useParcel(targets);
  const all = parcels(tasks, 'all');
  const entries =
    filter === 'all'
      ? all
      : all.filter(([, group]) => group[0].incoming === (filter === 'receiving'));
  // A tucked ledger opens again when a new parcel arrives.
  const [tucked, setTucked] = useState<string>();
  const newest = all[0]?.[0];
  const pending = tasks.some((task) => contentPending(task.stage));
  const logOpen = tasks.length > 0 && (pending || tucked !== newest);
  const roomy = logOpen && expanded;
  const focused = tasks.some((row) => row.key === focusKey);
  useEffect(() => {
    if (!focused) return;
    setTucked(undefined);
    setFilter('all');
    const frame = requestAnimationFrame(() => {
      const row = list.current?.querySelector<HTMLElement>('.is-focused');
      row?.scrollIntoView({ block: 'nearest' });
      row?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [focusKey, focused]);
  const notice = paused
    ? t('common:paused')
    : !peers.length
      ? t('common:unpaired')
      : !targets.length
        ? t('transfers:noTarget')
        : !available
          ? t('home:noneConnected')
          : null;
  const count = selection?.names.length ?? 0;
  return (
    <div
      className="transfers-page"
      data-ledger={!logOpen ? 'empty' : roomy ? 'wide' : 'open'}
      data-drag={over}
      data-packed={!!selection}
    >
      <ReceiveFolder />
      <section className="post-ledger" aria-label={t('common:transfers')}>
        <div className="ledger-cover" aria-hidden="true" />
        <ParcelArrival
          newest={all[0]?.[0]}
          incoming={!!all[0]?.[1][0].incoming}
          visible={entries[0]?.[0] === all[0]?.[0]}
        />
        <header className="ledger-heading">
          <h2>{t('common:transfers')}</h2>
          <button
            type="button"
            className="parcel-address"
            onClick={() => setChoosing(true)}
            disabled={!peers.length}
            aria-haspopup="dialog"
          >
            <span>
              {targets.length
                ? t('home:sendTo', { count: targets.length })
                : t('home:chooseDevices')}
            </span>
            <span className="stamp-face">
              <GroveStamp />
              <span>{t('home:chooseStamp')}</span>
            </span>
          </button>
        </header>
        <div className="parcel-tray" aria-busy={busy}>
          <button
            type="button"
            className="kraft-parcel"
            disabled={busy}
            aria-label={selection ? t('transfers:review') : t('transfers:chooseFiles')}
            onClick={selection ? () => setReview(true) : choose}
          >
            <img src="/mascot/parcel.webp" alt="" draggable={false} />
          </button>
          <div className="parcel-copy" aria-live="polite">
            {over ? (
              <strong>{t('transfers:release')}</strong>
            ) : selection ? (
              <button
                type="button"
                onClick={() => setReview(true)}
                title={selection.names.join('\n')}
              >
                <strong>{selection.names[0]}</strong>
                {count > 1 && <span>{t('transfers:moreFiles', { count: count - 1 })}</span>}
                <ChevronDown size={16} />
              </button>
            ) : (
              <strong>{t('transfers:trayTitle')}</strong>
            )}
            {notice ? (
              <small>{notice}</small>
            ) : !selection && !logOpen ? (
              <small>{t('transfers:trayHint')}</small>
            ) : null}
          </div>
          <div className="parcel-actions">
            {selection ? (
              <>
                <button
                  className="post-action"
                  type="button"
                  disabled={!!notice || busy}
                  onClick={() => {
                    setFilter('all');
                    void submit();
                  }}
                >
                  <Send size={16} />
                  {t('transfers:sendFiles')}
                </button>
                <button
                  className="tray-clear"
                  type="button"
                  title={t('transfers:clearTray')}
                  aria-label={t('transfers:clearTray')}
                  disabled={busy}
                  onClick={clear}
                >
                  <X size={18} />
                </button>
              </>
            ) : (
              <button className="post-action" type="button" disabled={busy} onClick={choose}>
                <Upload size={17} />
                {t('transfers:chooseFiles')}
              </button>
            )}
          </div>
        </div>
        {!logOpen && tasks.length > 0 && (
          <button className="ledger-bookmark" type="button" onClick={() => setTucked(undefined)}>
            <BookOpen size={15} />
            {t('transfers:ledger')} · {all.length}
          </button>
        )}
        {logOpen && (
          <>
            <div className="ledger-tools">
              <ChoiceRail className="transfer-filter segmented" label={t('transfers:filter')}>
                {(['all', 'sending', 'receiving'] as const).map((key) => (
                  <button key={key} aria-pressed={filter === key} onClick={() => setFilter(key)}>
                    {t(`transfers:filter${key}`)}
                  </button>
                ))}
              </ChoiceRail>
              <div className="ledger-controls">
                {!pending && (
                  <button
                    type="button"
                    className="ledger-expand ledger-tuck"
                    title={t('transfers:tuck')}
                    aria-label={t('transfers:tuck')}
                    onClick={() => {
                      setExpanded(false);
                      setFilter('all');
                      setTucked(newest);
                    }}
                  >
                    <ChevronDown size={19} />
                  </button>
                )}
                <button
                  className="ledger-expand"
                  type="button"
                  aria-pressed={roomy}
                  onClick={() => setExpanded(!roomy)}
                  title={t(roomy ? 'transfers:shrinkLog' : 'transfers:expandLog')}
                  aria-label={t(roomy ? 'transfers:shrinkLog' : 'transfers:expandLog')}
                >
                  {roomy ? <ChevronsRight size={18} /> : <ChevronsLeft size={18} />}
                </button>
              </div>
            </div>
            <ul className="content-transfers" ref={list} aria-label={t('common:transfers')}>
              {entries.map(([key, group]) => (
                <LedgerEntry key={key} tasks={group} focusKey={focusKey} />
              ))}
              {!entries.length && <li className="empty-direction">{t('transfers:emptyFlow')}</li>}
            </ul>
          </>
        )}
      </section>
      {choosing && <TargetPicker onClose={() => setChoosing(false)} />}
      {selection && review && (
        <Dialog title={t('transfers:selectedFiles')} onClose={() => setReview(false)}>
          <ul className="parcel-names">
            {selection.names.map((name, i) => (
              <li key={i}>{name}</li>
            ))}
          </ul>
          <button
            className="post-action"
            type="button"
            onClick={() => {
              setReview(false);
              void choose();
            }}
          >
            <FolderOpen size={17} />
            {t('transfers:chooseOther')}
          </button>
        </Dialog>
      )}
    </div>
  );
}
