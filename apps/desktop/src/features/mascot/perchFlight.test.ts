import { describe, expect, it } from 'vitest';
import { advanceFlight, flightPose, type Flight } from './perchFlight';

const home = { phase: 0, velocity: 0 };
const history = { phase: 1, velocity: 0 };
function sample(start: Flight, target: 0 | 1, interval: number) {
  const steps = [start];
  for (let i = 0; i < 150; i++) {
    const next = advanceFlight(steps.at(-1)!, target, interval);
    steps.push(next);
    if (next.phase === target) break;
  }
  return steps;
}

describe('perch flight', () => {
  it.each([8, 16, 33, 250])(
    'anticipates, travels and lands at a %i ms frame interval',
    (interval) => {
      const going = sample(home, 1, interval);
      const returning = sample(history, 0, interval);
      expect(going.at(-1)).toEqual(history);
      expect(returning.at(-1)).toEqual(home);
      const path = going.map(flightPose);
      expect(path[1].crouch).toBeGreaterThan(0);
      expect(path[1].position).toBe(0);
      expect(Math.max(...path.map((x) => x.lift))).toBeGreaterThan(0.95);
      expect(path.at(-1)).toMatchObject({ position: 1, lift: 0, wing: 0, crouch: 0 });
      for (let i = 1; i < path.length; i++) {
        expect(path[i].position).toBeGreaterThanOrEqual(path[i - 1].position);
        expect(path[i].position - path[i - 1].position).toBeLessThan(0.14);
        expect(flightPose(returning[i]).position).toBeCloseTo(1 - path[i].position);
      }
    },
  );
  it('brakes on an interrupted flight without cutting to either perch', () => {
    const mid = { phase: 0.46, velocity: 1 };
    const reversed = sample(mid, 0, 16);
    expect(reversed[1].phase).toBeGreaterThan(mid.phase);
    expect(reversed[1].velocity).toBeLessThan(mid.velocity);
    expect(reversed.at(-1)).toEqual(home);
    for (let i = 1; i < reversed.length; i++) {
      const now = flightPose(reversed[i]);
      const prev = flightPose(reversed[i - 1]);
      expect(Math.abs(now.position - prev.position)).toBeLessThan(0.06);
      expect(Math.abs(now.lift - prev.lift)).toBeLessThan(0.16);
    }
  });
  it('keeps a balanced pose when both feet are planted', () => {
    for (const rest of [history, home]) {
      expect(flightPose(rest)).toMatchObject({ weight: 0, wing: 0, lift: 0, crouch: 0, curl: 0 });
    }
  });
});
