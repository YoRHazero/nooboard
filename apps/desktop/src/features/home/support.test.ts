import { describe, it, expect } from 'vitest';
import { createSupport, stepSupport } from './support';

describe('branch support', () => {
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
  it('drives the gust independently of the landing and clears it on interruption', () => {
    const values = new Map<string, string>();
    const canopy = {
      style: { setProperty: (name: string, value: string) => values.set(name, value) },
    } as unknown as HTMLElement;
    const support = createSupport();
    support.bindCanopy(canopy);
    support.load(6, 0, 0.98);
    expect(values.get('--gust')).toBe('0.98');
    support.load(6, 0, 0.64);
    expect(values.get('--gust')).toBe('0.64');
    support.load(6, 0);
    expect(values.get('--gust')).toBe('0');
  });
  it('keeps the spring and letter edge independent through sheet remounts', () => {
    const properties = new Map<string, string>();
    const sheet = {
      style: {
        setProperty(key: string, value: string) {
          properties.set(key, value);
        },
      },
    } as unknown as HTMLElement;
    const support = createSupport();
    support.bindSheet(sheet);
    support.load(6, 0.75);
    expect(properties.get('--opening')).toBe('0.75');
    expect(Number(properties.get('--depth'))).toBeCloseTo(6 / 72);
    support.bindSheet(null);
    support.load(6, 0);
    support.bindSheet(sheet);
    expect(properties.get('--opening')).toEqual('0');
  });
});
