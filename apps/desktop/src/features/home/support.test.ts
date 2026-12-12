import { describe, it, expect } from 'vitest';
import { stepSupport, keyOutline } from './support';

describe('send key', () => {
  it.each([8, 16, 33, 120])('releases, lands and settles at %i ms intervals', (dt) => {
    let state = { depth: 6, velocity: 0 };
    for (let i = 0; i < 100; i++) state = stepSupport(state, 0, dt);
    expect(state.depth).toBeCloseTo(0, 3);
    const depths = [];
    for (let i = 0; i < 100; i++) {
      state = stepSupport(state, 6, dt);
      depths.push(state.depth);
    }
    expect(Math.max(...depths)).toBeGreaterThan(6);
    expect(Math.max(...depths)).toBeLessThan(8);
    expect(state.depth).toBeCloseTo(6, 3);
  });
  it('preserves velocity when a press reverses mid-flight', () => {
    const first = stepSupport({ depth: 6, velocity: 0 }, 13, 32);
    const split = stepSupport(first, 13, 32);
    const whole = stepSupport({ depth: 6, velocity: 0 }, 13, 64);
    expect(split.depth).toBeCloseTo(whole.depth);
    expect(split.velocity).toBeCloseTo(whole.velocity);
    expect(stepSupport(first, 0, 1).depth).toBeGreaterThan(first.depth);
  });
  it('only moves the contact edge, keeping the footprint fixed', () => {
    expect(keyOutline(0)).toContain('150 4.00');
    expect(keyOutline(12)).toContain('150 16.00');
    expect(keyOutline(12).split('266 4')[1]).toEqual(keyOutline(0).split('266 4')[1]);
  });
});
