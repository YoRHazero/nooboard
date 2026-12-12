import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useSelectTargetsMutation } from './queries/useSelectTargetsMutation';
import { type Problem, errorText, toProblem } from '../../shared/i18n/errors';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, useRef, useState } from 'react';
import { canSend, peerState, shortNoobId } from '../devices/index';
import { DeviceIcon, DeviceName } from '../devices/index';
import { Button } from '../../shared/ui/controls';
import { Dialog } from '../../shared/ui/Dialog';

export function TargetPicker({
  onClose,
  draft,
}: {
  onClose: () => void;
  draft?: { ids: string[]; update: (ids: string[]) => void };
}) {
  const selectTargetsMutation = useSelectTargetsMutation();

  const { t } = useI18n();
  const peers = useSnapshot((s) => s.peers);
  const manualTargets = useSnapshot((s) => s.manualTargets);
  const settings = useSnapshot((s) => s.settings);
  const [own, setOwn] = useState([...manualTargets]);
  const selected = draft?.ids ?? own;
  const setSelected = draft?.update ?? setOwn;
  const inline = !!draft;
  const [error, setError] = useState<Problem | null>(null);
  const tray = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!inline || !tray.current) return;
    const panel = tray.current;
    (panel.querySelector('input') ?? panel.querySelector('button'))?.focus({ preventScroll: true });
    panel.closest('.clipboard-card')?.scrollIntoView({ block: 'nearest' });
  }, [inline]);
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
                disabled={saving}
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
      <div className="dialog-actions">
        <Button disabled={saving} onClick={close}>
          {t('common:cancel')}
        </Button>
        <Button variant="primary" disabled={saving} onClick={() => void save()}>
          {t('transfers:saveSelection')}
        </Button>
      </div>
    </>
  );
  if (inline)
    return (
      <section
        ref={tray}
        aria-label={t('transfers:targetsTitle')}
        className="target-tray"
        onKeyDown={(e) => {
          if (e.key === 'Escape') close();
        }}
      >
        <h2>{t('transfers:targetsTitle')}</h2>
        {content}
      </section>
    );
  return (
    <Dialog title={t('transfers:targetsTitle')} onClose={close}>
      {content}
    </Dialog>
  );
}
