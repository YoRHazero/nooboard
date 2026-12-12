import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '../../shared/i18n/react';
import { Dialog } from '../../shared/ui/Dialog';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { Mascot, type Gesture } from '../mascot';
import { useMailbox } from '../mailbox';
import { useWorkspaceMotion } from '../settings';
import { usePerchFlight } from './usePerchFlight';
import { LocalPanel } from './LocalPanel';

const ignoreLayout = () => {};
export function Companion({ history, onSettings }: { history: boolean; onSettings(): void }) {
  const { t } = useI18n();
  const { onPlayback } = useMailbox();
  const [interaction, gesture] = useState<{ id: number; motion: Gesture }>();
  const [open, setOpen] = useState(false);
  const local = useSnapshot((s) => s.localDevice);
  const reduce = !useWorkspaceMotion();
  const { host, flight } = usePerchFlight(history, reduce);
  const react = useCallback(
    (motion: Gesture) => gesture((prev) => ({ id: (prev?.id ?? 0) + 1, motion })),
    [],
  );
  const addresses = useSnapshot((s) => s.manualTargets.join(','));
  const previous = useRef(addresses);
  useEffect(() => {
    if (addresses !== previous.current && !history && !reduce) react('curious');
    previous.current = addresses;
  }, [addresses, history, react, reduce]);
  return (
    <>
      <div ref={host} className="companion">
        <button
          className="perch"
          aria-label={t('home:companion')}
          title={local.deviceName + ' · ' + t('home:syncControls')}
          onClick={() => {
            react('hop');
            setOpen(true);
          }}
          onPointerEnter={() => {
            if (!flight.current.velocity) react('curious');
          }}
        >
          <Mascot
            companion
            flight={flight}
            onLayout={ignoreLayout}
            onPlayback={onPlayback}
            interaction={interaction}
          />
        </button>
      </div>
      {open && (
        <Dialog
          title={local.deviceName + ' · ' + t('home:syncControls')}
          onClose={() => setOpen(false)}
        >
          <LocalPanel
            onSettings={() => {
              setOpen(false);
              onSettings();
            }}
          />
        </Dialog>
      )}
    </>
  );
}
