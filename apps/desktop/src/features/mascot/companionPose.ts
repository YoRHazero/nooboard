import type { Clip } from './motions';

export const duration: Record<Clip, number> = {
  idle: 5,
  offline: 6,
  paused: 0.6,
  curious: 0.84,
  hop: 0.94,
  capture: 0.68,
  send: 1.98,
  receive_text: 2.96,
  receive_file: 2.96,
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
  incoming?: boolean;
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

// The bird and the wind have different timing. Cotton turns late, ducks under
// the first dip, then reaches the corner just before the top of the jump.
function receivePose(p: number) {
  const air = 1 - clamp((p - 0.085) / (0.49 - 0.085));
  const sheet = ramp(p, 0.79, 0.952);
  const notice = beat(p, 0.046, 0.19, 0.335);
  const track = ramp(p, 0.092, 0.32) * (1 - ramp(p, 0.604, 0.765));
  const duck = beat(p, 0.302, 0.376, 0.429);
  const jump = clamp((p - 0.404) / 0.196);
  const lift = 4 * jump * (1 - jump);
  const reach = beat(p, 0.37, 0.48, 0.58);
  const grip = beat(p, 0.489, 0.536, 0.605);
  const land = beat(p, 0.598, 0.643, 0.709);
  const spring = beat(p, 0.635, 0.695, 0.758);
  const turn = beat(p, 0.646, 0.801, 0.995);
  const pass = beat(p, 0.709, 0.802, 0.921);
  const ruffle = beat(p, 0.872, 0.938, 1);
  const shake = ruffle * Math.sin(13 * Math.PI * (p - 0.92));
  const flutter = ramp(p, 0.369, 0.435) * (1 - ramp(p, 0.545, 0.633));
  const flap = (2 * Math.PI * (p - 0.438)) / 0.113;
  const blink = Math.max(beat(p, 0.472, 0.5, 0.532), beat(p, 0.597, 0.631, 0.666), 0.76 * ruffle);
  return {
    height: 0.74 * lift,
    sway: 0.19 * lift,
    tuck: 0.6 * lift,
    swing: 0,
    stretch:
      0.046 * notice -
      0.132 * duck +
      0.049 * reach -
      0.036 * grip -
      0.148 * land +
      0.046 * spring -
      0.055 * pass +
      0.026 * ruffle,
    wing:
      0.14 * duck +
      flutter * (0.86 + 0.44 * Math.cos(flap)) +
      0.34 * land +
      0.18 * spring +
      0.22 * pass +
      0.24 * ruffle,
    flutter: 0.18 * flutter * Math.sin(flap),
    eyes: 1 - 0.985 * blink,
    tilt:
      -0.17 * notice +
      0.09 * duck -
      0.15 * lift +
      0.15 * grip +
      0.145 * land -
      0.09 * spring +
      0.09 * pass +
      0.105 * shake,
    pitch:
      -0.17 * notice -
      0.125 * track +
      0.104 * duck -
      0.21 * reach +
      0.183 * grip +
      0.31 * land +
      0.36 * pass,
    yaw: 1.19 * track - 0.79 * turn + 0.116 * shake,
    curl:
      0.18 * notice -
      0.32 * duck +
      0.28 * lift -
      0.37 * land +
      0.24 * spring -
      0.25 * pass -
      0.28 * shake,
    bill:
      0.57 * beat(p, 0.381, 0.466, 0.497) +
      0.095 * ramp(p, 0.485, 0.5) * (1 - sheet) +
      0.21 * beat(p, 0.772, 0.808, 0.859),
    gust:
      beat(p, 0, 0.119, 0.267) -
      0.24 * beat(p, 0.255, 0.302, 0.36) +
      0.36 * beat(p, 0.34, 0.42, 0.59) +
      0.58 * beat(p, 0.745, 0.84, 0.974),
    delivery: {
      incoming: true,
      air,
      sheet,
      // Pivot about the captured corner. The far edge lags the change of direction.
      roll: 0.018 - 0.34 * grip - 0.21 * land - 0.74 * spring - 1.46 * turn - 0.19 * pass,
    },
  };
}

function sendPose(p: number) {
  const dip = beat(p, 0.025, 0.29, 0.455);
  const toss = beat(p, 0.485, 0.62, 0.88);
  const follow = beat(p, 0.73, 0.82, 1);
  const pull = beat(p, 0.26, 0.385, 0.5);
  return {
    height: 0,
    tuck: 0,
    swing: 0,
    stretch: -0.071 * dip + 0.053 * toss - 0.026 * follow,
    wing: 0.27 * dip + 0.85 * beat(p, 0.5, 0.64, 0.805),
    eyes: 1 - 0.93 * pulse((p - 0.22) / 0.105),
    tilt: -0.135 * pull + 0.035 * dip - 0.068 * toss,
    pitch: 0.53 * dip - 0.18 * toss + 0.09 * follow,
    yaw: -0.71 * beat(p, 0, 0.24, 0.52) + 0.94 * beat(p, 0.365, 0.635, 1),
    curl: -0.235 * dip + 0.26 * toss + 0.24 * pull + 0.088 * follow,
    delivery: {
      air: ramp(p, 0.62, 0.955),
      sheet: 1 - ramp(p, 0.04, 0.29),
      roll: 0.19 + 0.016 * dip - 0.055 * toss,
    },
  };
}

// The sill has its own rhythm. The chest rises first, then the wings and
// forelock follow. Only the longer blink lets the head sink into the down.
export function sillPose(time: number, wire = false): CottonPose {
  const glance = wire ? beat(time % 18, 4.8, 6.05, 7.45) : 0;
  const phase = time * 1.65 + 0.18 * Math.sin(time * 0.73);
  const breath = Math.sin(phase);
  const t = time % 22;
  const drowsy = beat(t, 9.3, 9.85, 10.65);
  const blink = beat(t, 3.15, 3.29, 3.52) + beat(t, 16.8, 16.96, 17.21);
  const slowBlink = ramp(t, 9.42, 9.69) * (1 - ramp(t, 9.96, 10.37));
  return {
    height: 0,
    swing: 0,
    tuck: 0,
    stretch: 0.015 * breath - 0.032 * drowsy,
    wing: 0.018 * Math.sin(phase - 0.4),
    eyes: 1 - 0.97 * (blink + slowBlink),
    tilt: -0.025 * drowsy - 0.105 * glance,
    pitch: 0.024 - 0.012 * breath,
    headDip: 0.095 * drowsy + 0.16 * glance,
    headTurn: 0.27 * glance,
    yaw: 0.36,
    curl: 0.03 * Math.sin(phase - 0.7) - 0.075 * drowsy,
  };
}

// Angles are relative to the relaxed pose. A planted foot only leaves the surface during flight.
export function companionPose(clip: Clip, time: number): CottonPose {
  const p = clamp(time / duration[clip]);
  if (clip === 'send') return sendPose(p);
  if (clip === 'receive_text' || clip === 'receive_file') return receivePose(p);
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

export interface CottonPose {
  height: number;
  stretch: number;
  swing: number;
  tuck: number;
  wing: number;
  eyes: number;
  pitch: number;
  yaw: number;
  tilt: number;
  curl: number;
  roll?: number;
  sway?: number;
  flutter?: number;
  gust?: number;
  delivery?: LetterPose;
  // Signed values select a single wing in model space.
  headTurn?: number;
  headDip?: number;
  preen?: number;
  fan?: number;
  bill?: number;
}
