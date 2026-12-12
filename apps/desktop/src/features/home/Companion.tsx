import type { Support } from './support';
import { useLayoutEffect, useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '../../shared/i18n/react';
import * as Popover from '@radix-ui/react-popover';
import { X } from 'lucide-react';
import { IconButton } from '../../shared/ui/controls';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { Mascot, type Gesture } from '../mascot';
import { useMailbox } from '../mailbox';
import { useWorkspaceMotion } from '../settings';
import { usePerchFlight } from './usePerchFlight';
import { LocalPanel } from './LocalPanel';

const ignoreLayout = () => {};
export function Companion({
  inspecting,
  support,
  onSettings,
}: {
  inspecting: boolean;
  support: Support;
  onSettings(): void;
}) {
  const { t } = useI18n();
  const { onPlayback } = useMailbox();
  const [interaction, gesture] = useState<{ id: number; motion: Gesture }>();
  const [open, setOpen] = useState(false);
  const local = useSnapshot((s) => s.localDevice);
  const reduce = !useWorkspaceMotion();
  const { host, flight } = usePerchFlight(inspecting, reduce);
  useLayoutEffect(() => {
    support.bindFoot(host.current);
    return () => support.bindFoot(null);
  }, [support, host]);
  const react = useCallback(
    (motion: Gesture) => gesture((prev) => ({ id: (prev?.id ?? 0) + 1, motion })),
    [],
  );
  const addresses = useSnapshot((s) => s.manualTargets.join(','));
  const previous = useRef(addresses);
  useEffect(() => {
    if (addresses !== previous.current && !inspecting && !reduce) react('curious');
    previous.current = addresses;
  }, [addresses, inspecting, react, reduce]);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <div ref={host} className="companion">
        <Popover.Trigger asChild>
          <button
            className="perch"
            aria-label={t('home:companion')}
            title={local.deviceName + ' · ' + t('home:syncControls')}
            onClick={() => {
              react('hop');
            }}
            onPointerEnter={() => {
              if (!flight.current.velocity) react('curious');
            }}
          >
            <Mascot
              companion
              flight={flight}
              onLoadChange={support.load}
              onLayout={ignoreLayout}
              onPlayback={onPlayback}
              interaction={interaction}
            />
          </button>
        </Popover.Trigger>
      </div>
      <Popover.Portal>
        <Popover.Content
          className="perch-menu"
          updatePositionStrategy="always"
          side={inspecting ? 'bottom' : 'left'}
          sideOffset={1}
          collisionPadding={12}
          aria-label={local.deviceName + ' · ' + t('home:syncControls')}
        >
          <header>
            <h2>{t('home:syncControls')}</h2>
            <Popover.Close asChild>
              <IconButton label={t('common:closeDialog')}>
                <X size={16} />
              </IconButton>
            </Popover.Close>
          </header>
          <LocalPanel
            onSettings={() => {
              setOpen(false);
              onSettings();
            }}
          />
          <Popover.Arrow className="menu-point" width={18} height={9} />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
