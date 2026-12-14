// Phase runs from the clipboard perch (0) to the history perch (1).
// Reverse the same path, including the takeoff and landing, without resetting the pose.
interface Stroke {
  phase: number;
  velocity: number;
}

// The lateral hop and the long flight can overlap, for example when opening
// history before the bird has landed. Both live in the same canvas.
export interface Flight extends Stroke {
  hop?: Stroke;
}

export const flightDuration = 796;
const clamp = (n: number) => Math.min(1, Math.max(0, n));
const smooth = (x: number) => x * x * (3 - 2 * x);

export function advanceFlight(
  previous: Stroke,
  destination: 0 | 1,
  elapsedMs: number,
  duration = flightDuration,
): Stroke {
  const dt = Math.min(40, Math.max(0, elapsedMs));
  const target = destination === 1 ? 1 : -1;
  const delta = target - previous.velocity;
  const velocity = previous.velocity + Math.sign(delta) * Math.min(Math.abs(delta), dt / 48);
  const phase = clamp(previous.phase + (dt * (previous.velocity + velocity)) / (2 * duration));
  return { phase, velocity: phase === destination ? 0 : velocity };
}

function stroke({ phase, velocity }: Stroke) {
  const t = clamp((phase - 0.2) / 0.6);
  const lift = 4 * t * (1 - t);
  const edge = Math.min(phase, 1 - phase);
  const weight = smooth(clamp(edge / 0.21));
  // Load the branch before either jump and let the crest trail the body.
  const crouch = Math.sin(Math.PI * clamp(edge / 0.21)) ** 2;
  const wobble = Math.sin(Math.PI * clamp(edge / 0.2) * 2) * crouch;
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
    curl: 0.23 * lift - 0.2 * crouch + 0.23 * wobble,
    wobble,
  };
}

const resting = { phase: 0, velocity: 0 };

export function advancePerches(
  current: Flight,
  inspecting: boolean,
  near: boolean,
  elapsed: number,
): Flight {
  return {
    ...advanceFlight(current, inspecting ? 1 : 0, elapsed),
    hop: advanceFlight(current.hop ?? resting, near ? 1 : 0, elapsed, 665),
  };
}

// Use the full crossing, including Cotton's crouch and landing. The butterfly
// banks into the glide and dips through the gap above the moss at mid-flight.
export function butterflyPose({ hop = resting }: Flight) {
  const side = smooth(hop.phase);
  const glide = 4 * side * (1 - side);
  return {
    side,
    dip: 2 * glide * glide - glide,
    bank: hop.velocity * glide,
  };
}

export function flightPose({ phase, velocity, hop }: Flight) {
  const flight = stroke({ phase, velocity });
  const step = stroke(hop ?? resting);
  // At the top of the long flight the two starting points coincide.
  const mix = (1 - flight.weight) * (1 - flight.position);
  const hopLift = step.lift * (1 - flight.lift) * (1 - flight.position);
  return {
    position: flight.position,
    branch: step.position,
    hopLift,
    weight: flight.weight + step.weight * mix,
    lift: flight.lift + hopLift,
    crouch: flight.crouch * (1 - step.lift) + step.crouch * mix,
    heading: flight.heading + step.heading * mix * 0.85,
    wing: flight.wing + step.wing * mix * 0.68,
    curl: flight.curl + step.curl * mix,
    wobble: flight.wobble + step.wobble * mix,
  };
}
