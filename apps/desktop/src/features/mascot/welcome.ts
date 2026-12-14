import { beat, ramp, type CottonPose } from './companionPose';

// Only the opening beat overlaps loading. Even on a slow first launch there
// is time to look out of the leaves before committing to the jump.
export const welcomeDuration = 2;
export function welcomeTime(startedAt: number, readyAt: number) {
  return Math.min(0.4, Math.max(0, (readyAt - startedAt) / 1000));
}

// A new action starts immediately. Keep only a diminishing offset from the
// last entrance pose so the bird can fly directly to the book or the letter.
export function createWelcome(startedAt: number, readyAt: number) {
  const start = readyAt - welcomeTime(startedAt, readyAt) * 1000;
  let interrupted: number | undefined;
  return (pose: CottonPose, now: number, interrupt: boolean) => {
    const elapsed = Math.max(0, (now - start) / 1000);
    if (interrupt) interrupted ??= elapsed;
    const t = interrupted ?? elapsed;
    const release = interrupted === undefined ? 0 : ramp(elapsed - t, 0, 0.265);
    if (t >= welcomeDuration || release === 1) return;
    return applyWelcome(pose, t, 1 - release);
  };
}

export function applyWelcome(pose: CottonPose, t: number, weight = 1) {
  const peek = ramp(t, 0.345, 0.623);
  const hesitate = ramp(t, 0.81, 1.035);
  const look = beat(t, 0.49, 0.66, 0.84);
  const tuck = beat(t, 0.8, 1.016, 1.156);
  const u = Math.max(0, Math.min(1, (t - 1.04) / 0.54));
  const glide = 1 - weight * (1 - ramp(u, 0, 1));
  const drop = 1 - weight * (1 - (u * u - 0.21 * u * (1 - u)));
  const airborne = 1 - ramp(t, 1.515, 1.58);
  const wings = ramp(t, 1.012, 1.162) * (1 - ramp(t, 1.48, 1.661));
  const strokes = ((t - 1.155) * Math.PI * 2) / 0.223;
  const land = beat(t, 1.565, 1.663, 1.781);
  const settle = beat(t, 1.664, 1.79, 1.97);
  const fluff = beat(t, 1.716, 1.846, 2);
  const shake = fluff * Math.sin((t - 1.74) * Math.PI * 15);

  pose.roll = weight * (0.83 * (1 - ramp(t, 1.036, 1.4)) - 0.09 * beat(t, 1.324, 1.475, 1.58));
  pose.tuck += weight * (0.96 * airborne);
  pose.yaw += weight * (-0.49 * peek * (1 - glide) + 0.46 * look - 0.13 * wings + 0.11 * shake);
  pose.headDip = weight * (0.17 * look + 0.19 * beat(t, 0.71, 0.823, 0.949));
  pose.tilt += weight * (0.16 * look - 0.16 * tuck + 0.158 * wings - 0.116 * land + 0.084 * shake);
  pose.pitch += weight * (0.23 * tuck - 0.17 * wings + 0.21 * land - 0.1 * settle);
  pose.stretch += weight * (-0.092 * tuck + 0.04 * wings - 0.151 * land + 0.042 * settle);
  pose.wing += weight * (wings * (0.86 + 0.469 * Math.cos(strokes)) + 0.28 * land + 0.34 * fluff);
  pose.flutter = weight * (wings * 0.14 * Math.sin(strokes));
  pose.eyes *=
    1 - weight * 0.985 * Math.max(beat(t, 0.723, 0.783, 0.835), beat(t, 1.55, 1.625, 1.742));
  pose.curl += weight * (-0.26 * tuck + 0.28 * wings - 0.38 * land + 0.175 * settle - 0.24 * shake);
  pose.gust =
    (pose.gust ?? 0) +
    weight * (0.6 * beat(t, 0.31, 0.55, 0.827) - 0.33 * tuck + 0.75 * beat(t, 1.057, 1.213, 1.47));

  return {
    peek: peek - 0.55 * hesitate,
    glide,
    drop,
    scale: 0.66 + 0.34 * glide,
    startle: weight * beat(t, 1.482, 1.695, 2),
    contact: 1 - weight * (1 - ramp(t, 1.563, 1.589)),
  };
}

export type Arrival = ReturnType<typeof applyWelcome>;
