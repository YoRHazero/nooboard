import { expect, it } from 'vitest';
import { displacement, lensNormal, lensPosition } from './lens';
it('limits optical displacement to the rim and mirrors the caps', () => {
  const left = lensNormal(2, 18, 130, 36)!;
  const right = lensNormal(128, 18, 130, 36)!;
  expect(left.offset).toBeGreaterThan(0);
  expect(left.offset).toBeCloseTo(right.offset);
  expect(left.x).toBe(-right.x);
  expect(lensNormal(65, 18, 130, 36)).toBeNull();
  expect(lensNormal(0, 0, 130, 36)).toBeNull();
});
it('retains an unstretched rest pose and bounds drag travel', () => {
  expect(lensPosition(100, 80, 140, 300)).toEqual({ left: 100, scaleX: 1, scaleY: 1 });
  expect(lensPosition(100, 80, -10, 300).left).toBe(0);
  const edge = lensPosition(100, 80, 350, 300);
  expect(edge.left).toBe(220);
  expect(edge.scaleX).toBeGreaterThan(1);
  expect(edge.scaleY).toBeLessThan(1);
});

it('uses neutral displacement outside the lens and over the label', () => {
  for (const x of [-1, 0, 20, 65, 110, 130, 131])
    expect(displacement(x, 18, 130, 36)).toEqual([128, 128]);
  expect(displacement(64, -4, 130, 36)).toEqual([128, 128]);
});
it('bends each side inward with the same strength', () => {
  const [left, mid] = displacement(3, 18, 130, 36);
  const [right] = displacement(127, 18, 130, 36);
  expect(left).toBeGreaterThan(128);
  expect(left + right).toBe(256);
  expect(mid).toBe(128);
  const [x, top] = displacement(56, 3, 130, 36);
  expect(x).toBe(128);
  expect(top).toBeGreaterThan(128);
  expect(top + displacement(56, 33, 130, 36)[1]).toBe(256);
});
