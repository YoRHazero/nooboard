import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useSelectTargetsMutation } from './queries/useSelectTargetsMutation';
import { type Problem, errorText, toProblem } from '../../shared/i18n/errors';
import { useI18n } from '../../shared/i18n/react';
import { useState } from 'react';
import { canSend, peerState, shortNoobId } from '../devices/index';
import { DeviceIcon, DeviceName } from '../devices/index';
import { Button } from '../../shared/ui/controls';
import { Dialog } from '../../shared/ui/Dialog';

export function TargetPicker({ onClose }: { onClose: () => void }) {
  const selectTargetsMutation = useSelectTargetsMutation();

  const { t } = useI18n();
  const peers = useSnapshot((s) => s.peers);
  const manualTargets = useSnapshot((s) => s.manualTargets);
  const settings = useSnapshot((s) => s.settings);
  const [selected, setSelected] = useState([...manualTargets]);
  const [error, setError] = useState<Problem | null>(null);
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
  return (
    <Dialog title={t('transfers:targetsTitle')} onClose={close}>
      <ul className="target-picker">
        {peers.map((peer) => (
          <li key={peer.noobId}>
            <label>
              <input
                type="checkbox"
                disabled={saving}
                checked={selected.includes(peer.noobId)}
                onChange={() =>
                  setSelected((ids) =>
                    ids.includes(peer.noobId)
                      ? ids.filter((id) => id !== peer.noobId)
                      : [...ids, peer.noobId],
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
    </Dialog>
  );
}
