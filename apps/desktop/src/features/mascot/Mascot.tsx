import type { CompanionSupport } from './companionScene';
import type { ContentKind } from '../../shared/contracts.generated';
import { usePreferenceStore } from '../settings';
import { onBackendEvent } from '../../shared/events';
import { getBackendSnapshot, subscribeBackendSnapshot } from '../../shared/backend';
import { useI18n } from '../../shared/i18n/react';
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { Playback, type PlaybackState } from './playback';
import type { IdlePerch } from './idleBehavior';
import type { Flight } from './perchFlight';
import type { BirdScene } from './scene';
import type { TargetLayout } from './targets';
import { posterTargets } from './poster';
import type { Gesture } from './motions';
import { previewMotions, type PreviewMotion } from './motionPreview';

type Stage = Pick<
  BirdScene,
  'sleep' | 'wake' | 'theme' | 'setReduced' | 'dispose' | 'seekPreview'
> & { play(clip: PreviewMotion, serial: number | null, kind?: ContentKind): void };

export function Mascot({
  onLayout,
  companion = false,
  active = true,
  welcome = false,
  sill = false,
  flight,
  perch,
  support,
  onPlayback,
  motionPreview = false,
  interaction,
}: {
  companion?: boolean;
  active?: boolean;
  welcome?: boolean;
  sill?: boolean;
  flight?: RefObject<Flight>;
  perch?: RefObject<IdlePerch | null>;
  support?: CompanionSupport;
  onLayout: (targets: TargetLayout) => void;
  onPlayback: (state: PlaybackState) => void;
  motionPreview?: boolean;
  interaction?: { id: number; motion: Gesture };
}) {
  const { t } = useI18n();
  const appearance = usePreferenceStore((state) => state.appearance);
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<Stage | null>(null);
  const controller = useRef<Playback | null>(null);
  const visible = useRef(active);
  const atWindow = useRef(sill);
  const firstVisit = useRef(welcome);
  const syncVisibility = useRef<() => void>(null);
  useLayoutEffect(() => {
    visible.current = active;
    if (atWindow.current !== sill && active) controller.current?.suspend();
    atWindow.current = sill;
    if (!active || !welcome) firstVisit.current = false;
    syncVisibility.current?.();
  }, [active, welcome, sill]);
  const [performing, setPerforming] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  const [motion, setMotion] = useState<PreviewMotion>('idle');
  const [progress, setProgress] = useState(0);
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    setLoaded(false);
    setFailed(false);
    const abort = new AbortController();
    const subscriptions: (() => void)[] = [];
    const fallback = new ResizeObserver(() => {
      const element = host.current;
      if (!scene.current && element?.clientWidth && element.clientHeight)
        onLayout(posterTargets(element.clientWidth, element.clientHeight));
    });
    fallback.observe(host.current!);
    const preference = matchMedia('(prefers-reduced-motion: reduce)');
    const finish = (serial: number) => control.finish(serial);
    const startedAt = performance.now();
    const load = companion
      ? import('./companionScene').then((m) =>
          m.createCompanion(host.current!, finish, abort.signal, flight, support, perch, {
            startedAt,
            welcome: () => firstVisit.current,
          }),
        )
      : import('./scene').then((module) =>
          module.createScene(
            host.current!,
            finish,
            abort.signal,
            onLayout,
            motionPreview
              ? {
                  changed: (name) => {
                    setMotion(name);
                    setProgress(0);
                  },
                }
              : undefined,
          ),
        );
    void load
      .then((stage) => {
        if (abort.signal.aborted) {
          stage.dispose();
          return;
        }
        scene.current = stage;
        fallback.disconnect();
        setLoaded(true);
        let sleeping = false;
        const hidden = () =>
          !visible.current || document.hidden || getBackendSnapshot().host.visible === false;
        const visibility = () => {
          const next = hidden();
          if (next === sleeping) {
            if (next) stage.sleep();
            return;
          }
          sleeping = next;
          if (next) {
            if (companion) {
              stage.sleep();
              control.suspend();
            } else {
              if (motionPreview) stage.play('idle', null);
              else control.reset();
              stage.sleep();
            }
          } else stage.wake();
        };
        const update = () => {
          const state = getBackendSnapshot();
          if (!motionPreview)
            control.setMode(
              state.settings.paused
                ? 'paused'
                : !state.peers.some((peer) => peer.online)
                  ? 'offline'
                  : 'idle',
              !hidden(),
            );
          const reduced =
            usePreferenceStore.getState().appearance.reducedMotion || preference.matches;
          setReduced(reduced);
          stage.setReduced(reduced);
          visibility();
        };
        syncVisibility.current = visibility;
        subscriptions.push(
          onBackendEvent((event) => {
            if (motionPreview || hidden()) return;
            if (!atWindow.current) control.event(event);
            else if (
              (event.type === 'received' || event.type === 'sent') &&
              event.contentTask &&
              event.contentNode === 'started'
            ) {
              control.gesture(event.type === 'received' ? 'hop' : 'curious');
            }
          }),
          subscribeBackendSnapshot(update),
          usePreferenceStore.subscribe(update),
        );
        preference.addEventListener('change', update);
        document.addEventListener('visibilitychange', visibility);
        subscriptions.push(
          () => preference.removeEventListener('change', update),
          () => document.removeEventListener('visibilitychange', visibility),
        );
        update();
      })
      .catch(() => {
        /* The static scene keeps the workspace usable without WebGL. */
        if (!abort.signal.aborted) setFailed(true);
      });
    let incomingKind: ContentKind | undefined;
    const control = new Playback(
      (clip, serial) => {
        setMotion(clip);
        scene.current?.play(clip, serial, incomingKind);
      },
      (state) => {
        incomingKind =
          state.active === 'receive_file'
            ? getBackendSnapshot().activities.find((row) => row.id === state.activityId)
                ?.contentKind
            : undefined;
        setPerforming(state.active !== null);
        onPlayback(state);
      },
    );
    controller.current = control;
    return () => {
      syncVisibility.current = null;
      abort.abort();
      fallback.disconnect();
      subscriptions.forEach((unsubscribe) => unsubscribe());
      onPlayback({ active: null, activityId: null });
      scene.current?.dispose();
      scene.current = null;
      controller.current = null;
    };
  }, [companion, flight, perch, support, onLayout, onPlayback, motionPreview]);
  useEffect(() => {
    if (
      interaction &&
      visible.current &&
      scene.current &&
      !motionPreview &&
      !document.hidden &&
      getBackendSnapshot().host.visible !== false
    )
      controller.current?.gesture(interaction.motion);
  }, [interaction, motionPreview]);
  useEffect(() => {
    const media = matchMedia('(prefers-color-scheme: dark)');
    const repaint = () => requestAnimationFrame(() => scene.current?.theme());
    repaint();
    media.addEventListener('change', repaint);
    return () => media.removeEventListener('change', repaint);
  }, [appearance.theme]);
  return (
    <div
      className="mascot"
      data-motion={motion}
      data-performing={motionPreview ? motion !== 'idle' : performing}
    >
      {!companion && <span className="sr-only">{t('home:stageDescription')}</span>}
      {companion && failed && (
        <picture>
          {appearance.theme !== 'light' && (
            <source
              srcSet="/mascot/companion-dark.webp"
              media={appearance.theme === 'system' ? '(prefers-color-scheme: dark)' : undefined}
            />
          )}
          <img className="mascot__poster" src="/mascot/companion-light.webp" alt="" />
        </picture>
      )}
      {!companion && !loaded && !motionPreview && (
        <picture>
          {appearance.theme !== 'light' && (
            <source
              srcSet="/mascot/poster-dark.jpg"
              media={appearance.theme === 'system' ? '(prefers-color-scheme: dark)' : undefined}
            />
          )}
          <img className="mascot__poster" src="/mascot/poster.jpg" alt="" />
        </picture>
      )}
      <div className="mascot__canvas" ref={host} />
      {motionPreview && (
        <div className="mascot__motion-controls" role="group" aria-label={t('home:motionPreview')}>
          <span>{t('home:motionPreview')}</span>
          {previewMotions.map((name) => (
            <button
              key={name}
              type="button"
              disabled={!loaded}
              aria-pressed={loaded && motion === name}
              onClick={() => {
                setProgress(0);
                scene.current?.play(name, null);
              }}
            >
              {t(`home:motion_${name}`)}
            </button>
          ))}
          {loaded && (
            <label className="mascot__motion-scrubber">
              {t('home:motionInspect')}
              <input
                type="range"
                min="0"
                max="100"
                step="0.5"
                value={progress}
                onChange={(event) => {
                  const value = Number(event.target.value);
                  setProgress(value);
                  scene.current?.seekPreview(value / 100);
                }}
              />
              <output>{progress}%</output>
            </label>
          )}
          {!loaded && (
            <small role={failed ? 'alert' : 'status'}>
              {t(failed ? 'home:motionLoadFailed' : 'home:motionLoading')}
            </small>
          )}
          {loaded && reduced && <small>{t('home:motionStill')}</small>}
        </div>
      )}
    </div>
  );
}
