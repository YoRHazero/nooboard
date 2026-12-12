import { expect, it } from 'vitest';
import { lensNormal, lensPosition } from './lens';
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
