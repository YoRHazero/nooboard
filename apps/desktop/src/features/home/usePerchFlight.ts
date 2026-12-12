import { useLayoutEffect, useRef } from 'react';
import { advanceFlight, flightPose, type Flight } from '../mascot';

// One clock drives the live canvas, its hit target and its contact shadow.
// The route can change direction while the bird is still airborne.
export function usePerchFlight(inspecting: boolean, reduce: boolean) {
  const destination = inspecting && !reduce ? 1 : 0;
  const host = useRef<HTMLDivElement>(null);
  const flight = useRef<Flight>({ phase: destination, velocity: 0 });
  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    let frame = 0;
    let last = performance.now();
    const apply = () => {
      const pose = flightPose(flight.current);
      element.style.setProperty('--crossing', String(pose.position));
      element.style.setProperty('--lift', String(pose.lift));
    };
    function settle() {
      cancelAnimationFrame(frame);
      flight.current = { phase: destination, velocity: 0 };
      apply();
    }
    function tick(now: number) {
      flight.current = advanceFlight(flight.current, destination, now - last);
      last = now;
      apply();
      if (flight.current.phase !== destination) frame = requestAnimationFrame(tick);
    }
    if (reduce || document.hidden || flight.current.phase === destination) {
      settle();
      return;
    }
    frame = requestAnimationFrame(tick);
    document.addEventListener('visibilitychange', settle, { once: true });
    return () => {
      document.removeEventListener('visibilitychange', settle);
      cancelAnimationFrame(frame);
    };
  }, [destination, reduce]);
  return { host, flight };
}
