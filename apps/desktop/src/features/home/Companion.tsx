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
  const { onPlayback, performing, anchor } = useMailbox();
  const [interaction, gesture] = useState<{ id: number; motion: Gesture }>();
  const [open, setOpen] = useState(false);
  const local = useSnapshot((s) => s.localDevice);
  const reduce = !useWorkspaceMotion();
  const [near, move] = useState(false);
  const paused = useSnapshot((s) => s.settings.paused);
  const visible = useSnapshot((s) => s.host.visible !== false);
  const { host, flight } = usePerchFlight(inspecting, near, reduce);
  const [watching, watch] = useState(false);
  const canHop = !reduce && !inspecting && !open && !paused && visible;
  // Use the activity being performed, not a newer item queued behind it.
  useLayoutEffect(() => {
    if (!canHop || performing) watch(false);
    if (canHop && performing && anchor) move(true);
  }, [canHop, performing, anchor]);
  useEffect(() => {
    if (!canHop || performing) return;
    // Crossing the workspace on the way to Send shouldn't call the bird.
    if (watching) {
      const timer = window.setTimeout(() => {
        watch(false);
        move(!near);
      }, 180);
      return () => window.clearTimeout(timer);
    }
    const timer = window.setInterval(
      () => {
        if (!document.hidden && !host.current?.matches(':hover,:focus-within')) move(!near);
      },
      near ? 7200 : 17500,
    );
    return () => window.clearInterval(timer);
  }, [canHop, watching, performing, host, near]);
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
      <div ref={host} className="roost">
        <div className="bough" aria-hidden="true" />
        {canHop && (
          <button
            type="button"
            className="beckon"
            aria-label={t('home:beckon')}
            disabled={performing}
            onPointerMove={(event) => {
              if (event.pointerType === 'mouse' && !event.buttons && !flight.current.hop?.velocity)
                watch(true);
            }}
            onPointerLeave={() => watch(false)}
            onClick={() => {
              watch(false);
              move(!near);
            }}
          >
            <span className="butterfly" aria-hidden="true">
              <i />
              <i />
            </span>
          </button>
        )}
        <div className="companion">
          <Popover.Trigger asChild>
            <button
              className="perch"
              aria-label={t('home:companion')}
              title={local.deviceName + ' · ' + t('home:syncControls')}
              onClick={() => {
                react('hop');
              }}
              onPointerEnter={() => {
                if (!flight.current.velocity && !flight.current.hop?.velocity) react('curious');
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
