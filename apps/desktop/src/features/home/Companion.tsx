import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { FileText, Image, Files } from 'lucide-react';
import { useI18n } from '../../shared/i18n/react';
import { Dialog } from '../../shared/ui/Dialog';
import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { Mascot, type Gesture, type PlaybackState } from '../mascot';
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
  const [playing, setPlaying] = useState<PlaybackState>({ active: null, activityId: null });
  const local = useSnapshot((s) => s.localDevice);
  const kind = useSnapshot(
    (s) =>
      s.activities.find((a) => a.id === playing.activityId)?.contentKind ??
      (playing.active === 'receive_file' ? 'Files' : 'Text'),
  );
  const reduce = !useWorkspaceMotion();
  const { host, flight } = usePerchFlight(history, reduce);
  const anchor = useRef<HTMLButtonElement>(null);
  const icon = useRef<HTMLSpanElement>(null);
  const notify = useCallback(
    (state: PlaybackState) => {
      setPlaying(state);
      onPlayback(state);
    },
    [onPlayback],
  );
  const Icon = kind === 'Image' ? Image : kind === 'Files' ? Files : FileText;
  useEffect(() => {
    const token = icon.current;
    const clip = playing.active;
    const outgoing = clip === 'send';
    if (!token || (!outgoing && clip !== 'receive_text' && clip !== 'receive_file') || reduce)
      return;
    // Stop an in-progress paper trail on navigation instead of replaying it on the next sheet.
    if (flight.current.phase !== Number(history) || flight.current.velocity !== 0) return;
    const nav = document.querySelector('[data-workspace="transfers"]')?.getBoundingClientRect();
    const sheet = document
      .querySelector('.clipboard-card, .history-detail')
      ?.getBoundingClientRect();
    if (!nav || !sheet) return;
    const bird = anchor.current?.getBoundingClientRect();
    if (!bird || bird.bottom <= nav.bottom) return;
    const beak = { left: bird.left + bird.width * 0.37, top: bird.top + bird.height * 0.48 };
    token.style.left = beak.left + 'px';
    token.style.top = beak.top + 'px';
    const point = (x: number, y: number, angle: number, size: number) =>
      `translate(${x - beak.left}px,${y - beak.top}px) rotate(${angle}deg) scale(${size})`;
    const path = [
      { transform: point(sheet.left + sheet.width * 0.42, sheet.top + 50, -12, 0.4), opacity: 0 },
      { transform: point(beak.left - 65, beak.top + 26, 9, 1), opacity: 1 },
      { transform: point(beak.left, beak.top, -13, 0.85), opacity: 1 },
      { transform: point(beak.left - 38, beak.top - 32, -21, 0.85), opacity: 1 },
      { transform: point(nav.left + nav.width / 2, nav.top + 10, 0, 0.2), opacity: 0 },
    ];
    const animation = token.animate(outgoing ? path : path.reverse(), {
      duration: 920,
      easing: 'cubic-bezier(.35,0,.25,1)',
    });
    return () => animation.cancel();
  }, [playing, reduce, history, flight]);
  const react = (motion: Gesture) => gesture((prev) => ({ id: (prev?.id ?? 0) + 1, motion }));
  return (
    <>
      <div ref={host} className="companion">
        <button
          ref={anchor}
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
            onPlayback={notify}
            interaction={interaction}
          />
        </button>
        {createPortal(
          <span className="parcel" aria-hidden="true" ref={icon}>
            <Icon size={19} />
          </span>,
          document.body,
        )}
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
