import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useUpdateSyncSettingsMutation } from '../settings/queries/useUpdateSyncSettingsMutation';
import { useBeginPairingMutation } from './queries/useBeginPairingMutation';
import { useDiscoverMutation } from './queries/useDiscoverMutation';
import { type Problem, problem, errorText, toProblem } from '../../shared/i18n/errors';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, useState } from 'react';
import { ArrowRight, RefreshCw, Radio, Monitor, ChevronDown } from 'lucide-react';
import { Dialog } from '../../shared/ui/Dialog';
import { Button } from '../../shared/ui/controls';
import { shortNoobId } from './selectors';
import { validAddress } from './selectors';

export function DiscoverDialog({ onClose }: { onClose: () => void }) {
  const discoverMutation = useDiscoverMutation();
  const beginPairingMutation = useBeginPairingMutation();
  const updateSyncSettingsMutation = useUpdateSyncSettingsMutation();

  const { t } = useI18n();
  const onboarding = useSnapshot((s) => s.onboarding);
  const peers = useSnapshot((s) => s.peers);
  const settings = useSnapshot((s) => s.settings);
  const [refreshing, setRefreshing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [manual, setManual] = useState(false);
  const [address, setAddress] = useState('');
  const [error, setError] = useState<Problem | null>(null);
  const refresh = async () => {
    setRefreshing(true);
    setError(null);
    try {
      await discoverMutation.mutateAsync([]);
    } catch (e) {
      setError(toProblem(e));
    } finally {
      setTimeout(() => setRefreshing(false), 600);
    }
  };
  useEffect(() => {
    void discoverMutation.mutateAsync([]).catch((e) => setError(toProblem(e)));
  }, []);
  const connect = async (address: string, expected?: string) => {
    if (!expected && !validAddress(address)) {
      setError(problem('invalidAddress'));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await beginPairingMutation.mutateAsync([address, expected]);
      onClose();
    } catch (e) {
      setError(toProblem(e));
    } finally {
      setBusy(false);
    }
  };
  const devices = onboarding?.nearby ?? [];
  return (
    <Dialog title={t('devices:add')} onClose={onClose}>
      <div className="discover-intro">
        <img src="/mascot/icon.png" alt={t('common:bird')} />
        <strong>{t('devices:findBird')}</strong>
      </div>
      <div className="discover-heading">
        <span>
          <Radio size={14} />
          {t('devices:nearby')}
        </span>
        <Button variant="quiet" disabled={refreshing || busy} onClick={() => void refresh()}>
          <RefreshCw size={14} className={refreshing ? 'is-spinning' : ''} />
          {refreshing ? t('devices:searching') : t('devices:refresh')}
        </Button>
      </div>
      <ul className="discover-list" aria-label={t('devices:nearby')}>
        {devices.map((device) => {
          const peer = peers.find((p) => p.noobId === device.noobId);
          const canPairAgain = peer?.connectionState === 'unpaired';
          const paired = !!peer && !canPairAgain;
          return (
            <li key={device.key}>
              <Monitor size={22} />
              <div className="device-name">
                <strong>{device.deviceName}</strong>
                <code title={device.noobId}>{shortNoobId(device.noobId, devices)}</code>
                <code>{device.addresses.join(', ')}</code>
              </div>
              <Button
                disabled={busy || paired || !device.addresses.length}
                onClick={() => void connect(device.addresses[0], device.noobId)}
              >
                {paired
                  ? t('devices:paired')
                  : t(canPairAgain ? 'devices:pairAgain' : 'devices:pair')}
                {!paired && <ArrowRight size={14} />}
              </Button>
            </li>
          );
        })}
        {!devices.length && (
          <li className="discover-empty">
            <Radio size={22} />
            <p>
              {t('devices:noneNearby')}
              <span>{t('devices:discoveryHelp')}</span>
            </p>
          </li>
        )}
      </ul>
      {(error || onboarding?.error) && (
        <p role="alert" className="form-error">
          {errorText((error || onboarding?.error)!)}
        </p>
      )}
      <label className="checkbox-label discover-visibility">
        <input
          type="checkbox"
          checked={settings.discoverable ?? true}
          onChange={(e) =>
            void updateSyncSettingsMutation
              .mutateAsync([{ discoverable: e.target.checked }])
              .catch((e) => setError(toProblem(e)))
          }
        />
        {t('devices:discoverable')}
      </label>
      <div className="discover-manual">
        <button className="text-button" onClick={() => setManual(!manual)} aria-expanded={manual}>
          {t('devices:addByAddress')}
          <ChevronDown size={14} />
        </button>
        {manual && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void connect(address.trim());
            }}
          >
            <label className="form-field">
              <span>{t('devices:pairingAddress')}</span>
              <input
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                placeholder="192.168.1.38:24817"
                autoComplete="off"
                spellCheck={false}
              />
            </label>
            <Button variant="primary" disabled={busy || !address.trim()} type="submit">
              {t('devices:startPairing')}
              <ArrowRight size={14} />
            </Button>
          </form>
        )}
      </div>
    </Dialog>
  );
}
