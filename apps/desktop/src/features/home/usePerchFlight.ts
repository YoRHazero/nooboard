import { useCallback, useLayoutEffect, useRef } from 'react';
import { advancePerches, butterflyPose, flightPose, type Flight } from '../mascot';

// One clock drives the live canvas, its hit target and its contact shadow.
// The route can change direction while the bird is still airborne.
export function usePerchFlight(inspecting: boolean, near: boolean, reduce: boolean) {
  const destination = inspecting ? 1 : 0;
  const branch = near ? 1 : 0;
  const host = useRef<HTMLDivElement>(null);
  const flight = useRef<Flight>({
    phase: destination,
    velocity: 0,
    hop: { phase: branch, velocity: 0 },
  });
  const landed = useCallback(
    () => flight.current.phase === destination && flight.current.hop?.phase === branch,
    [destination, branch],
  );
  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    let frame = 0;
    let last = performance.now();
    const apply = () => {
      const pose = flightPose(flight.current);
      const butterfly = butterflyPose(flight.current);
      // Passing over a history row must never intercept its click.
      element.toggleAttribute('data-crossing', !!flight.current.velocity);
      element.toggleAttribute('data-flying', !landed());
      element.style.setProperty('--step', String(pose.branch));
      element.style.setProperty('--hop-lift', String(pose.hopLift));
      element.style.setProperty('--butterfly-side', String(butterfly.side));
      element.style.setProperty('--butterfly-dip', String(butterfly.dip));
      element.style.setProperty('--butterfly-bank', String(butterfly.bank));
      element.style.setProperty('--crossing', String(pose.position));
      element.style.setProperty('--lift', String(pose.lift));
    };
    function settle() {
      cancelAnimationFrame(frame);
      flight.current = { phase: destination, velocity: 0, hop: { phase: branch, velocity: 0 } };
      apply();
    }
    function tick(now: number) {
      flight.current = advancePerches(flight.current, inspecting, near, now - last);
      last = now;
      apply();
      if (!landed()) frame = requestAnimationFrame(tick);
    }
    if (reduce || document.hidden || landed()) {
      settle();
      return;
    }
    // Include the crouch and landing, when the moss position is already at an endpoint.
    apply();
    frame = requestAnimationFrame(tick);
    document.addEventListener('visibilitychange', settle, { once: true });
    return () => {
      document.removeEventListener('visibilitychange', settle);
      cancelAnimationFrame(frame);
    };
  }, [inspecting, near, destination, branch, reduce, landed]);
  return { host, flight, landed };
}
