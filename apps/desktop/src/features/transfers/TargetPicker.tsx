import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useSelectTargetsMutation } from './queries/useSelectTargetsMutation';
import { type Problem, errorText, toProblem } from '../../shared/i18n/errors';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, type RefObject, useState } from 'react';
import { canSend, peerState, shortNoobId } from '../devices/index';
import { DeviceIcon, DeviceName } from '../devices/index';
import { X } from 'lucide-react';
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
  const setSelected = (ids: string[]) => {
    if (!inline) return setOwn(ids);
    selectTargetsMutation.mutate([ids.filter((id) => peers.some((peer) => peer.noobId === id))]);
  };
  const [error, setError] = useState<Problem | null>(null);
  useEffect(() => {
    if (!inline || !tray?.current) return;
    const panel = tray.current;
    (panel.querySelector('input') ?? panel.querySelector('button'))?.focus({ preventScroll: true });
  }, [inline, tray]);
  const saving = selectTargetsMutation.isPending;
  const close = () => {
    if (!saving) onClose();
  };
  const save = async () => {
    if (saving) return;
    try {
      await selectTargetsMutation.mutateAsync([
        selected.filter((id) => peers.some((p) => p.noobId === id)),
      ]);
      onClose();
    } catch (reason) {
      setError(toProblem(reason));
    }
  };
  const content = (
    <>
      <ul className="target-picker">
        {peers.map((peer) => (
          <li key={peer.noobId}>
            <label>
              <input
                type="checkbox"
                disabled={!inline && saving}
                checked={selected.includes(peer.noobId)}
                onChange={() =>
                  setSelected(
                    selected.includes(peer.noobId)
                      ? selected.filter((id) => id !== peer.noobId)
                      : [...selected, peer.noobId],
                  )
                }
                aria-label={t('transfers:selectLabel', {
                  name: peer.deviceName,
                  id: shortNoobId(peer.noobId, peers),
                })}
              />
              <DeviceIcon platform={peer.platform} size={20} />
              <DeviceName device={peer} identities={peers} />
              <small>
                {canSend(peer)
                  ? t('common:canReceive')
                  : peer.connectionState === 'connected'
                    ? t('devices:notReceiving')
                    : peerState(peer, settings.paused).label}
              </small>
            </label>
          </li>
        ))}
      </ul>
      {error && (
        <p className="form-error" role="alert">
          {errorText(error)}
        </p>
      )}
      {!inline && (
        <div className="dialog-actions">
          <Button disabled={saving} onClick={close}>
            {t('common:cancel')}
          </Button>
          <Button variant="primary" disabled={saving} onClick={() => void save()}>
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
        aria-label={t('transfers:targetsTitle')}
        className="target-tray"
        onKeyDown={(e) => {
          if (e.key === 'Escape' && !e.nativeEvent.isComposing) {
            e.preventDefault();
            onClose();
          }
        }}
      >
        <header>
          <h2>{t('transfers:targetsTitle')}</h2>
          <IconButton label={t('common:close')} onClick={onClose}>
            <X size={16} />
          </IconButton>
        </header>
        {content}
      </section>
    );
  return (
    <Dialog title={t('transfers:targetsTitle')} onClose={close}>
      {content}
    </Dialog>
  );
}
