import type { Support } from './support';
import { useLayoutEffect, useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '../../shared/i18n/react';
import * as Popover from '@radix-ui/react-popover';
import { X } from 'lucide-react';
import { IconButton } from '../../shared/ui/controls';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { Mascot, type Gesture, type IdlePerch } from '../mascot';
import { useMailbox } from '../mailbox';
import { useWorkspaceMotion } from '../settings';
import { usePerchFlight } from './usePerchFlight';
import { LocalPanel } from './LocalPanel';

const ignoreLayout = () => {};
export function Companion({
  surface,
  active,
  support,
  onSettings,
}: {
  surface: 'book' | 'picker' | 'tree' | 'sill' | 'wire';
  active: boolean;
  support: Support;
  onSettings(): void;
}) {
  const { t } = useI18n();
  const perch = useRef<IdlePerch | null>(null);
  const { onPlayback, performing, anchor } = useMailbox();
  const [interaction, gesture] = useState<{ id: number; motion: Gesture }>();
  const [open, setOpen] = useState(false);
  const [near, move] = useState(false);
  const local = useSnapshot((s) => s.localDevice);
  const reduce = !useWorkspaceMotion();
  const paused = useSnapshot((s) => s.settings.paused);
  const visible = useSnapshot((s) => s.host.visible !== false) && active;
  const sill = surface === 'sill' || surface === 'wire';
  const inspecting = surface === 'picker' || surface === 'book';
  const { host, flight, landed } = usePerchFlight(inspecting, near, reduce || !visible || sill);
  const [hoverPending, setHoverPending] = useState(false);
  const available = !sill && !reduce && !open && !paused && visible;
  const canHop = available && !inspecting;
  const resting = available && surface !== 'picker' && !performing;
  // Use the activity being performed, not a newer item queued behind it.
  useLayoutEffect(() => {
    if (!canHop || performing || !landed()) setHoverPending(false);
    if (canHop && performing && anchor && anchor.kind !== 'received') move(true);
  }, [canHop, performing, anchor, landed, move]);
  // A hover and the click that follows it are one request. Once committed,
  // the flight owns the destination until both feet have landed.
  const beckon = useCallback(() => {
    setHoverPending(false);
    if (canHop && !performing && !document.hidden && landed()) move(!near);
  }, [canHop, performing, landed, near, move]);
  const cancelHover = useCallback(() => setHoverPending(false), []);
  useLayoutEffect(() => {
    if (!hoverPending) return;
    // A pass on the way to Send must not disturb the current idle pose.
    const timer = window.setTimeout(beckon, 180);
    window.addEventListener('blur', cancelHover);
    document.addEventListener('visibilitychange', cancelHover);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('blur', cancelHover);
      document.removeEventListener('visibilitychange', cancelHover);
    };
  }, [hoverPending, beckon, cancelHover]);
  useLayoutEffect(() => {
    if (!active) return;
    perch.current = resting
      ? {
          place: inspecting ? 'book' : near ? 'tip' : 'branch',
          hop() {
            if (canHop && !host.current?.matches(':hover,:focus-within')) move(!near);
          },
        }
      : null;
  }, [host, active, resting, inspecting, near, canHop, move]);
  useLayoutEffect(() => {
    if (!active || sill) {
      setOpen(false);
      return;
    }
    support.bindFoot(host.current);
    return () => support.bindFoot(null);
  }, [support, host, active, sill]);
  const react = useCallback(
    (motion: Gesture) => gesture((prev) => ({ id: (prev?.id ?? 0) + 1, motion })),
    [],
  );
  const addresses = useSnapshot((s) => s.manualTargets.join(','));
  const previous = useRef(addresses);
  useEffect(() => {
    if (addresses !== previous.current && !sill && !reduce && visible) react('curious');
    previous.current = addresses;
  }, [addresses, react, reduce, visible, sill]);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <div ref={host} className="roost" hidden={!active}>
        <div className="bough" aria-hidden="true" />
        {available && (
          <button
            type="button"
            className="beckon"
            aria-label={t('home:beckon')}
            disabled={inspecting || performing}
            aria-hidden={inspecting || undefined}
            data-receiving={
              !inspecting && performing && anchor?.kind === 'received' ? '' : undefined
            }
            onPointerMove={(event) => {
              if (event.pointerType === 'mouse' && !event.buttons && landed())
                setHoverPending(true);
            }}
            onPointerDown={cancelHover}
            onPointerLeave={cancelHover}
            onPointerCancel={cancelHover}
            onClick={beckon}
          >
            <span className="butterfly" aria-hidden="true">
              <i />
              <i />
            </span>
          </button>
        )}
        <div className="companion" inert={sill}>
          <Popover.Trigger asChild>
            <button
              className="perch"
              disabled={sill}
              aria-label={sill ? undefined : t('home:companion')}
              title={sill ? undefined : local.deviceName + ' · ' + t('home:syncControls')}
              onClick={() => {
                react('hop');
              }}
              onPointerEnter={() => {
                if (
                  !sill &&
                  !host.current?.hasAttribute('data-arriving') &&
                  !flight.current.velocity &&
                  !flight.current.hop?.velocity
                )
                  react('curious');
              }}
            >
              <Mascot
                companion
                active={active}
                sill={sill ? surface : false}
                welcome={canHop && !performing}
                flight={flight}
                perch={perch}
                support={support}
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
