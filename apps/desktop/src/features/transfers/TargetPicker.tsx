import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useSelectTargetsMutation } from './queries/useSelectTargetsMutation';
import { errorText, toProblem } from '../../shared/i18n/errors';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, type RefObject, useState, useRef } from 'react';
import { canSend, peerState, shortNoobId, DeviceIcon } from '../devices/index';
import { X, Search } from 'lucide-react';
import { recipients, type RecipientView } from './recipients';
import { ChoiceRail } from '../../shared/ui/ChoiceRail';
import { Button, IconButton } from '../../shared/ui/controls';
import { Dialog } from '../../shared/ui/Dialog';

export function TargetPicker({
  onClose,
  live,
  tray,
}: {
  onClose: () => void;
  live?: readonly string[];
  tray?: RefObject<HTMLElement | null>;
}) {
  const session = useSnapshot((s) => s.session);
  const selectTargetsMutation = useSelectTargetsMutation(session);

  const { t } = useI18n();
  const peers = useSnapshot((s) => s.peers);
  const manualTargets = useSnapshot((s) => s.manualTargets);
  const settings = useSnapshot((s) => s.settings);
  const [own, setOwn] = useState([...manualTargets]);
  const inline = !!live;
  const selected = live ?? own;
  const [view, setView] = useState<RecipientView>('all');
  const [query, setQuery] = useState('');
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const { rows, counts, chosen } = recipients(peers, selected, view, query);
  const searchable = peers.length > 5 || !!query || view !== 'all';
  const filters: Record<RecipientView, string> = {
    all: t('transfers:filterall'),
    available: t('common:canReceive'),
    selected: t('transfers:selected'),
  };
  useEffect(() => {
    if (list.current) list.current.scrollTop = 0;
  }, [query, view]);
  const pairedTargets = (ids: readonly string[]) => {
    const paired = new Set(peers.map((p) => p.noobId));
    return ids.filter((id) => paired.has(id));
  };
  const setSelected = (ids: string[]) => {
    if (!inline) return setOwn(ids);
    selectTargetsMutation.mutate([pairedTargets(ids)]);
  };
  const error = selectTargetsMutation.error;
  useEffect(() => {
    if (!inline || !tray?.current) return;
    const panel = tray.current;
    (panel.querySelector('input') ?? panel.querySelector('button'))?.focus({ preventScroll: true });
  }, [inline, tray]);
  const saving = selectTargetsMutation.isPending;
  const close = () => {
    if (!saving) onClose();
  };
  const save = () => {
    if (!saving) selectTargetsMutation.mutate([pairedTargets(selected)], { onSuccess: onClose });
  };
  const content = (
    <>
      {searchable && (
        <div className="recipient-tools">
          <div className="recipient-search">
            <Search size={15} aria-hidden="true" />
            <input
              ref={search}
              data-autofocus=""
              value={query}
              autoComplete="off"
              spellCheck={false}
              placeholder={t('transfers:findRecipient')}
              aria-label={t('transfers:findRecipient')}
              onChange={(e) => setQuery(e.currentTarget.value)}
            />
            {query && (
              <IconButton
                label={t('history:clearSearch')}
                onClick={() => {
                  setQuery('');
                  search.current?.focus();
                }}
              >
                <X size={14} />
              </IconButton>
            )}
          </div>
          <ChoiceRail className="recipient-filters" label={t('transfers:bookTitle')}>
            {(['all', 'available', 'selected'] as const).map((key) => (
              <button
                key={key}
                type="button"
                aria-pressed={view === key}
                onClick={() => setView(key)}
              >
                {filters[key]}
                <span>{counts[key]}</span>
              </button>
            ))}
          </ChoiceRail>
        </div>
      )}
      <ul className="target-picker" ref={list}>
        {rows.map((peer) => {
          const id = shortNoobId(peer.noobId, peers);
          const checked = chosen.has(peer.noobId);
          const ready = canSend(peer);
          const status = ready
            ? t('common:canReceive')
            : peer.connectionState === 'connected'
              ? t('transfers:receiveOff')
              : peerState(peer, settings.paused).label;
          const identity = { name: peer.deviceName, id };
          return (
            <li key={peer.noobId}>
              <label>
                <span className="recipient-device" aria-hidden="true">
                  <DeviceIcon platform={peer.platform} size={19} />
                </span>
                <span className="device-name">
                  <strong title={peer.deviceName}>{peer.deviceName}</strong>
                  <span className="recipient-detail">
                    <code title={peer.noobId}>{id}</code>
                    <span data-ready={ready}>{status}</span>
                  </span>
                </span>
                <input
                  type="checkbox"
                  disabled={!inline && saving}
                  checked={checked}
                  onChange={(e) => {
                    if (checked && view === 'selected') {
                      const row = e.currentTarget.closest('li');
                      const next = (
                        row?.nextElementSibling ?? row?.previousElementSibling
                      )?.querySelector('input');
                      (next ?? search.current)?.focus({ preventScroll: true });
                    }
                    setSelected(
                      checked
                        ? selected.filter((v) => v !== peer.noobId)
                        : [...selected, peer.noobId],
                    );
                  }}
                  aria-label={t('transfers:selectLabel', identity) + ' · ' + status}
                />
              </label>
              {peers.length > 1 && !(checked && counts.selected === 1) && (
                <button
                  type="button"
                  className="text-button recipient-only"
                  aria-label={t('transfers:onlyLabel', identity)}
                  disabled={!inline && saving}
                  onClick={(e) => {
                    e.currentTarget.parentElement
                      ?.querySelector('input')
                      ?.focus({ preventScroll: true });
                    setSelected([peer.noobId]);
                  }}
                >
                  {t('transfers:selectOnly')}
                </button>
              )}
            </li>
          );
        })}
        {!rows.length && (
          <li className="recipient-empty" role="status">
            {query.trim()
              ? t('transfers:noMatches')
              : view === 'selected'
                ? t('common:noSelection')
                : t('transfers:noAvailable')}
          </li>
        )}
      </ul>
      {error && (
        <p className="form-error" role="alert">
          {errorText(toProblem(error))}
        </p>
      )}
      {!inline && (
        <div className="dialog-actions">
          <Button disabled={saving} onClick={close}>
            {t('common:cancel')}
          </Button>
          <Button variant="primary" disabled={saving} onClick={save}>
            {t('transfers:saveSelection')}
          </Button>
        </div>
      )}
    </>
  );
  if (inline)
    return (
      <section
        ref={tray}
        aria-label={t('transfers:bookTitle')}
        className="target-tray"
        onKeyDown={(e) => {
          if (e.key === 'Escape' && !e.nativeEvent.isComposing) {
            e.preventDefault();
            onClose();
          }
        }}
      >
        <header>
          <h2>{t('transfers:bookTitle')}</h2>
          <IconButton label={t('common:close')} onClick={onClose}>
            <X size={16} />
          </IconButton>
        </header>
        {content}
      </section>
    );
  return (
    <Dialog className="recipient-dialog" title={t('transfers:targetsTitle')} onClose={close}>
      {content}
    </Dialog>
  );
}
