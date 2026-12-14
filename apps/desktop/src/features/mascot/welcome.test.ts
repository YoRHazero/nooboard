import { describe, it, expect } from 'vitest';
import { companionPose } from './companionPose';
import { createWelcome } from './welcome';

describe('Cotton arriving from the canopy', () => {
  it.each([0, 125, 400, 1400])('overlaps only the opening beat with a %i ms load', (load) => {
    const start = 880;
    const welcome = createWelcome(start, start + load);
    const end = start + Math.max(0, load - 400) + 2000;
    const at = (ms: number) => welcome(companionPose('idle', 0), ms, false);
    expect(at(start + load)?.peek).toBeLessThan(0.15);
    expect(at(end - 1350)?.peek).toBeCloseTo(1);
    expect(at(end - 1000)?.peek).toBeLessThan(0.51);
    expect(at(end - 1)?.contact).toBe(1);
    expect(at(end)).toBeUndefined();
  });

  it('unloads the branch until touchdown, then compresses and recovers', () => {
    const welcome = createWelcome(0, 0);
    const frame = (t: number) => {
      const pose = companionPose('idle', 0);
      const entry = welcome(pose, t, false)!;
      return { ...entry, pose };
    };
    expect(frame(630).pose.roll).toBeGreaterThan(0.6);
    expect(frame(780).pose.eyes).toBeLessThan(0.1);
    expect(frame(1155).pose.wing).toBeGreaterThan(1);
    expect(frame(1500).contact).toBe(0);
    expect(frame(1580).drop).toBe(1);
    expect(frame(1660)).toMatchObject({ contact: 1, glide: 1, drop: 1, scale: 1 });
    expect(frame(1660).pose.stretch).toBeLessThan(-0.13);
    expect(frame(1780).pose.stretch).toBeGreaterThan(0);
    expect(frame(1999).pose.roll).toBe(0);
  });

  it('blends out on interruption while a real delivery starts at once', () => {
    const welcome = createWelcome(0, 300);
    const first = welcome(companionPose('idle', 0), 700, false);
    const pose = companionPose('receive_text', 0);
    expect(welcome(pose, 700, true)).toEqual(first);
    const next = companionPose('receive_text', 0.145);
    const frame = welcome(next, 845, false)!;
    expect(frame.scale).toBeGreaterThan(first!.scale);
    expect(frame.scale).toBeLessThan(1);
    expect(next.delivery).toEqual(companionPose('receive_text', 0.145).delivery);
    expect(welcome(companionPose('idle', 0), 980, false)).toBeUndefined();
  });
});
