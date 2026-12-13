import { beat, ramp, type CottonPose } from './companionPose';

export interface IdlePerch {
  place: 'branch' | 'tip' | 'book';
  hop(): void;
}

const seconds = { preen: 3.6, doze: 6.4, stretch: 3.2, read: 2.9, watch: 1.45 };
const fade = 0.18;
type Action = keyof typeof seconds;
interface Frame {
  action: Action;
  side: number;
  t: number;
  weight: number;
}

// Only the scene's visible, unoccupied time counts. No queued gestures or timers
// can fire once a handoff, user interaction or change of perch takes over.
export function createIdleBehavior(random = Math.random) {
  let place: IdlePerch['place'] | undefined;
  let frame: Frame | undefined;
  let wait = 0;
  let release = 0;
  let last: Action | undefined;
  let side = 1;

  function next(): Action {
    if (place === 'book') return 'read';
    if (place === 'tip') return last === 'read' || random() < 0.5 ? 'watch' : 'read';
    if (!last) return 'preen';
    if (last === 'doze') return 'stretch';
    if (last === 'preen') return random() < 0.62 ? 'doze' : 'watch';
    return last === 'stretch' && random() < 0.72 ? 'watch' : 'preen';
  }

  return {
    get active() {
      return !!frame;
    },
    reset() {
      place = undefined;
      frame = undefined;
      last = undefined;
      release = 0;
    },
    advance(dt: number, perch?: IdlePerch | null) {
      if (perch?.place !== place) {
        place = perch?.place;
        if (frame && !release) release = fade;
        wait = place === 'tip' ? 4 + random() * 3 : 6 + random() * 4;
      }
      if (frame && release > 0) {
        release = Math.max(0, release - dt);
        frame.weight = ramp(release, 0, fade);
        if (!release) frame = undefined;
        return frame;
      }
      if (!perch) return;
      if (!frame) {
        wait -= dt;
        if (wait > 0) return;
        const action = next();
        if (action === 'preen') side *= -1;
        frame = {
          action,
          t: 0,
          side: action === 'watch' ? (place === 'tip' ? 1 : -1) : side,
          weight: 1,
        };
      }
      frame.t += dt / seconds[frame.action];
      // Keep looking at the butterfly through takeoff. The flight turns the
      // chest in the same direction as this last glance fades.
      if (frame.action === 'watch' && frame.t >= 0.8) {
        last = frame.action;
        wait = 6 + random() * 4;
        release = fade;
        perch.hop();
        return frame;
      }
      if (frame.t < 1) return frame;
      last = frame.action;
      frame = undefined;
      wait =
        last === 'doze'
          ? 1.2 + random()
          : place === 'tip'
            ? 3 + random() * 2
            : place === 'book'
              ? 16 + random() * 12
              : 8 + random() * 7;
    },
  };
}

// Layer offsets onto breathing and the current clip. On interruption the offsets
// fade from their exact last sample while the new clip runs from its first frame.
export function applyIdle(pose: CottonPose, { action, t, side, weight: w }: Frame) {
  const hold = (a: number, b: number, c: number, d: number) => ramp(t, a, b) * (1 - ramp(t, c, d));
  const close = (amount: number) => {
    pose.eyes *= 1 - 0.99 * w * amount;
  };
  switch (action) {
    case 'preen': {
      const turn = hold(0, 0.26, 0.61, 0.79);
      const wing = hold(0.09, 0.29, 0.6, 0.78);
      const nibble = beat(t, 0.21, 0.33, 0.425) + beat(t, 0.43, 0.56, 0.69);
      const fluff = beat(t, 0.71, 0.81, 0.98);
      const shake = fluff * Math.sin((t - 0.78) * Math.PI * 15);
      pose.headTurn = side * w * (0.48 * turn + 0.155 * nibble);
      pose.headDip = w * (0.075 * turn + 0.115 * nibble);
      pose.preen = side * w * wing;
      pose.bill = w * 0.25 * (beat(t, 0.24, 0.29, 0.34) + beat(t, 0.46, 0.51, 0.565));
      pose.tilt += w * side * (-0.112 * turn + 0.105 * shake);
      pose.yaw += w * side * (-0.115 * turn + 0.14 * shake);
      pose.stretch += w * (-0.043 * nibble + 0.043 * fluff);
      pose.wing += w * 0.32 * fluff;
      pose.curl += w * side * (0.22 * nibble - 0.31 * shake);
      close(hold(0.24, 0.305, 0.59, 0.71));
      break;
    }
    case 'doze': {
      const sink = hold(0.03, 0.39, 0.72, 0.8);
      const nod = beat(t, 0.1, 0.205, 0.31) + beat(t, 0.33, 0.46, 0.66);
      const startle = beat(t, 0.735, 0.805, 0.92);
      pose.headDip = w * (0.105 * nod + 0.069 * sink - 0.11 * startle);
      pose.pitch += w * (0.1 * nod + 0.086 * sink - 0.09 * startle);
      pose.stretch += w * (-0.076 * sink - 0.038 * nod + 0.052 * startle);
      pose.tilt -= side * w * 0.17 * sink;
      pose.wing += w * 0.24 * startle;
      pose.curl += w * (0.27 * sink - 0.42 * beat(t, 0.76, 0.85, 1));
      close(
        Math.max(
          0.87 * beat(t, 0, 0.18, 0.29),
          hold(0.275, 0.38, 0.735, 0.78),
          beat(t, 0.86, 0.885, 0.91),
        ),
      );
      break;
    }
    case 'stretch': {
      const reach = hold(0.095, 0.42, 0.62, 0.91);
      const yawn = beat(t, 0, 0.39, 0.76);
      pose.fan = side * w * reach;
      pose.bill = 0.56 * w * yawn;
      pose.pitch -= 0.28 * w * yawn;
      pose.tilt += side * w * 0.21 * reach;
      pose.stretch += w * (0.061 * reach - 0.058 * beat(t, 0.7, 0.88, 1));
      pose.curl -= 0.21 * w * reach;
      close(hold(0.06, 0.26, 0.54, 0.77));
      break;
    }
    case 'read': {
      const dip = hold(0, 0.28, 0.75, 1);
      const line = beat(t, 0.25, 0.58, 0.72);
      pose.pitch += w * (0.3 * dip + 0.1 * line);
      pose.yaw += w * (-0.35 * dip + 0.4 * line);
      pose.tilt += 0.11 * w * dip;
      pose.swing += 1.1 * w * dip * Math.sin(4 * Math.PI * t);
      pose.curl -= 0.14 * w * dip;
      close(beat(t, 0.57, 0.62, 0.68));
      break;
    }
    case 'watch': {
      const peer = hold(0.045, 0.41, 0.8, 1);
      pose.headTurn = side * w * 0.59 * peer;
      pose.tilt -= side * w * 0.18 * peer;
      pose.stretch += w * 0.042 * beat(t, 0.17, 0.53, 0.97);
      pose.headDip = w * 0.16 * peer;
      break;
    }
  }
  return w * hold(0, 0.14, 0.87, 1);
}
