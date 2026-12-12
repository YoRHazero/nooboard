// Phase runs from the clipboard perch (0) to the history perch (1).
// Reverse the same path, including the takeoff and landing, without resetting the pose.
export interface Flight {
  phase: number;
  velocity: number;
}

export const flightDuration = 620;
const clamp = (n: number) => Math.min(1, Math.max(0, n));
const smooth = (x: number) => x * x * (3 - 2 * x);

export function advanceFlight(previous: Flight, destination: 0 | 1, elapsedMs: number): Flight {
  const dt = Math.min(40, Math.max(0, elapsedMs));
  const target = destination === 1 ? 1 : -1;
  const delta = target - previous.velocity;
  const velocity = previous.velocity + Math.sign(delta) * Math.min(Math.abs(delta), dt / 48);
  const phase = clamp(
    previous.phase + (dt * (previous.velocity + velocity)) / (2 * flightDuration),
  );
  return { phase, velocity: phase === destination ? 0 : velocity };
}

export function flightPose({ phase, velocity }: Flight) {
  const t = clamp((phase - 0.14) / 0.72);
  const lift = 4 * t * (1 - t);
  const weight = smooth(clamp(Math.min(phase, 1 - phase) / 0.19));
  const crouch = Math.sin(Math.PI * clamp(Math.min(phase, 1 - phase) / 0.17)) ** 2;
  // Two strokes across a shallow arc. Face the destination before the feet lift.
  const beat = Math.sin(t * Math.PI * 2) ** 2;
  const heading = -velocity * weight;
  return {
    position: smooth(t),
    lift,
    weight,
    heading,
    crouch,
    wing: lift * (0.52 + 0.84 * beat),
    curl: 0.23 * lift - 0.2 * crouch,
  };
}
