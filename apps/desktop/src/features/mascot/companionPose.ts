import type { Clip } from './motions';

export const duration: Record<Clip, number> = {
  idle: 5,
  offline: 6,
  paused: 0.6,
  curious: 0.84,
  hop: 0.94,
  capture: 0.68,
  send: 1.98,
  receive_text: 2.02,
  receive_file: 2.02,
  success: 0.56,
  error: 0.86,
  resume: 0.58,
};
const clamp = (value: number) => Math.max(0, Math.min(value, 1));
const pulse = (p: number) => Math.sin(Math.PI * clamp(p)) ** 2;
function ease(value: number) {
  const t = clamp(value);
  return t * t * (3 - 2 * t);
}

export const ramp = (t: number, a: number, b: number) => ease((t - a) / (b - a));
export const beat = (t: number, start: number, peak: number, end: number) =>
  ramp(t, start, peak) * (1 - ramp(t, peak, end));

export interface LetterPose {
  air: number;
  sheet: number;
  roll: number;
}

/** The paper edge opens halfway through a handoff and seals at both endpoints. */
export function slotOpening(delivery?: LetterPose) {
  const sheet = delivery?.sheet ?? 0;
  return 2 * Math.sqrt(sheet * (1 - sheet));
}

// A postmark lands when the letter leaves the bird or disappears into the fold.
export function carrying(clip: Clip, delivery?: LetterPose) {
  if (!delivery) return false;
  return clip === 'send' ? delivery.air < 0.35 : delivery.sheet < 0.95;
}

/** Separation from the beak is zero throughout the carry. */
function deliveryPose(sending: boolean, p: number) {
  const pick = sending ? 0.29 : 0.31;
  const release = sending ? 0.62 : 0.7;
  const dip = sending ? beat(p, 0.025, pick, 0.455) : beat(p, 0.48, release, 0.94);
  const toss = sending ? beat(p, 0.485, release, 0.88) : 0;
  const scan = sending ? 0 : beat(p, 0, 0.2, 0.345);
  const catchWeight = sending ? 0 : beat(p, 0.295, 0.41, 0.565);
  const follow = sending ? beat(p, 0.73, 0.82, 1) : beat(p, 0.8, 0.915, 1);
  // Face the wooden peg on the left, then turn toward the canopy on the right.
  const towardPaper = sending ? beat(p, 0, 0.24, 0.52) : beat(p, 0.43, 0.7, 1);
  const towardTree = sending ? beat(p, 0.365, 0.635, 1) : beat(p, 0, 0.244, 0.61);
  const pull = sending ? beat(p, 0.26, 0.385, 0.5) : 0;
  // A quick wing flick on release. Receiving braces first, then the body gives under the catch.
  const spread = sending ? beat(p, 0.5, 0.64, 0.805) : beat(p, 0.18, 0.32, 0.535);
  const blink = sending ? pulse((p - 0.22) / 0.105) : pulse((p - 0.315) / 0.11);
  const air = sending ? ramp(p, release, 0.955) : 1 - ramp(p, 0.02, pick);
  const sheet = sending ? 1 - ramp(p, 0.04, pick) : ramp(p, release, 0.93);
  return {
    height: 0,
    tuck: 0,
    swing: 0,
    stretch: -0.071 * dip + 0.053 * toss + 0.036 * scan - 0.061 * catchWeight - 0.026 * follow,
    wing: 0.27 * dip + 0.85 * spread + 0.095 * catchWeight,
    eyes: 1 - 0.93 * blink,
    tilt: -0.135 * pull + 0.035 * dip - 0.13 * scan - 0.068 * toss - 0.07 * catchWeight,
    pitch: 0.53 * dip - 0.18 * toss - 0.153 * scan + 0.17 * catchWeight + 0.09 * follow,
    yaw: -0.71 * towardPaper + 0.94 * towardTree,
    curl: -0.235 * dip + 0.26 * toss + 0.24 * pull - 0.19 * catchWeight + 0.088 * follow,
    delivery: {
      air,
      sheet,
      roll: 0.19 + 0.016 * dip - 0.055 * toss + 0.095 * catchWeight,
    } satisfies LetterPose,
  };
}

// Angles are relative to the relaxed pose. A planted foot only leaves the surface during flight.
export function companionPose(clip: Clip, time: number) {
  const p = clamp(time / duration[clip]);
  if (clip === 'send' || clip === 'receive_text' || clip === 'receive_file')
    return deliveryPose(clip === 'send', p);
  const rest = clip === 'idle' || clip === 'offline';
  const breathing = rest ? Math.sin(time * 2.2) : 0;
  const jump = clip === 'hop';
  const launch = clamp((p - 0.21) / 0.47);
  const arc = jump ? 4 * launch * (1 - launch) : 0;
  const crouch = jump ? pulse(p / 0.22) + 0.58 * pulse((p - 0.68) / 0.24) : 0;
  const sleeping = clip === 'paused' ? ease(p) : clip === 'resume' ? 1 - ease(p) : 0;
  const turn = clip === 'curious' || clip === 'error' ? pulse(p) : 0;
  const nod = clip === 'capture' || clip === 'success' ? pulse(p) : 0;
  const blink = rest
    ? pulse((((time + 0.5) % 3.9) - 2.4) / 0.19)
    : jump || nod
      ? pulse((p - 0.08) / 0.15)
      : 0;
  return {
    delivery: undefined,
    height: 0.245 * arc,
    tuck: sleeping,
    swing: rest ? Math.sin(time * 3.1) : 0,
    stretch: 0.012 * breathing - 0.095 * crouch - 0.16 * sleeping + 0.03 * arc,
    wing: arc * 0.89 + turn * 0.11 + 0.025 * breathing,
    eyes: Math.max(0.055, 1 - blink - sleeping),
    tilt: turn * (clip === 'error' ? -0.32 : 0.28) + 0.03 * breathing,
    pitch: 0.28 * nod + 0.2 * sleeping + 0.12 * crouch - 0.09 * arc,
    yaw: 0.21 * turn,
    curl: 0.26 * arc - 0.21 * crouch + 0.04 * breathing,
  };
}

/** Signed values select a single wing. Positive is the bird's right in model space. */
export type CottonPose = ReturnType<typeof companionPose> & {
  headTurn?: number;
  headDip?: number;
  preen?: number;
  fan?: number;
  bill?: number;
};
