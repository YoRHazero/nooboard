import { describe, expect, it } from 'vitest';
import {
  advanceFlight,
  advancePerches,
  butterflyPose,
  flightPose,
  type Flight,
} from './perchFlight';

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

describe('tree perches', () => {
  it.each([0, 1])('keeps the butterfly at perch %i through a book round trip', (branch) => {
    const hop = { phase: branch, velocity: 0 };
    for (const crossing of [...sample(home, 1, 16), ...sample(history, 0, 16)]) {
      const state = { ...crossing, hop };
      expect(butterflyPose(state)).toEqual({ side: branch, dip: 0, bank: 0 });
      expect(flightPose(state)).toMatchObject({ branch, hopLift: 0 });
    }
  });

  it.each([1, -1])('glides under Cotton in direction %i and coasts past touchdown', (velocity) => {
    const at = (progress: number) => {
      const phase = velocity > 0 ? progress : 1 - progress;
      const state = { ...home, hop: { phase, velocity } };
      const butterfly = butterflyPose(state);
      return {
        bird: flightPose(state),
        butterfly,
        distance: velocity > 0 ? butterfly.side : 1 - butterfly.side,
      };
    };
    expect(at(0.16).bird.lift).toBe(0);
    expect(at(0.16).distance).toBeGreaterThan(0);
    expect(at(0.5).bird.lift).toBeCloseTo(1);
    expect(at(0.5).butterfly).toEqual({ side: 0.5, dip: 1, bank: velocity });
    expect(at(0.84).bird.lift).toBe(0);
    expect(at(0.84).distance).toBeLessThan(1);
  });

  it.each([8, 16, 33, 250])('hops laterally without lifting the whole workspace at %i ms', (dt) => {
    let state: Flight = home;
    for (const near of [true, false]) {
      let high = 0;
      for (let frame = 0; frame < 100; frame++) {
        state = advancePerches(state, false, near, dt);
        const pose = flightPose(state);
        const butterfly = butterflyPose(state);
        expect(pose.hopLift).toBe(pose.lift);
        expect(butterfly.dip).toBeGreaterThanOrEqual(-0.13);
        expect(butterfly.dip).toBeLessThanOrEqual(1);
        high = Math.max(high, pose.lift);
        expect(pose.position).toEqual(0);
        if (pose.lift > 0.4) expect(Math.sign(pose.heading)).toBe(near ? -1 : 1);
      }
      expect(high).toBeGreaterThan(0.95);
      expect(butterflyPose(state)).toEqual({ side: Number(near), dip: 0, bank: 0 });
      expect(flightPose(state)).toMatchObject({
        branch: Number(near),
        lift: 0,
        crouch: 0,
        wing: 0,
      });
    }
  });
  it('continues through a hop when history opens, returning to the same branch', () => {
    let state: Flight = { ...home, hop: { phase: 0.47, velocity: 1 } };
    for (const inspecting of [true, false]) {
      for (let i = 0; i < 55; i++) {
        const before = flightPose(state);
        state = advancePerches(state, inspecting, true, 16);
        const pose = flightPose(state);
        expect(pose.hopLift).toBeLessThanOrEqual(pose.lift);
        expect(pose.lift).toBeLessThanOrEqual(1);
        expect(Math.abs(pose.lift - before.lift)).toBeLessThan(0.19);
        expect(pose.weight).toBeLessThanOrEqual(1);
      }
      expect(flightPose(state)).toMatchObject({
        branch: 1,
        position: Number(inspecting),
        weight: 0,
        lift: 0,
      });
    }
  });
});

it('loads the bough before the hop and lets the body rock through the landing', () => {
  let flight: Flight = home;
  const at = (frames: number) => {
    for (let n = 0; n < frames; n++) flight = advancePerches(flight, false, true, 16);
    return flightPose(flight);
  };
  expect(at(6)).toMatchObject({ branch: 0, lift: 0 });
  expect(flightPose(flight).crouch).toBeGreaterThan(0.8);
  expect(at(16).lift).toBeGreaterThan(0.96);
  const landing = Array.from({ length: 24 }, () => at(1)).filter((p) => p.branch === 1);
  expect(Math.max(...landing.map((p) => p.wobble))).toBeGreaterThan(0.35);
  expect(Math.min(...landing.map((p) => p.wobble))).toBeLessThan(-0.35);
  expect(landing.at(-1)?.wobble).toBeCloseTo(0);
});
