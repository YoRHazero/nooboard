import { describe, expect, it, vi } from 'vitest';
import { createIdleBehavior, applyIdle, type IdlePerch } from './idleBehavior';
import { companionPose } from './companionPose';

function idleAt(place: IdlePerch['place']) {
  const hop = vi.fn();
  const idle = createIdleBehavior(() => 0.1);
  const perch = { place, hop };
  function advance(seconds: number) {
    let frame;
    for (let i = 0; i < Math.round(seconds * 50); i++) frame = idle.advance(0.02, perch);
    return frame;
  }
  return { idle, hop, advance, perch };
}

describe('Cotton at rest', () => {
  it('preens on alternating sides, nods off, stretches and looks before moving', () => {
    const { idle, hop, perch } = idleAt('branch');
    const actions: string[] = [];
    const sides: number[] = [];
    for (let i = 0; i < 3100; i++) {
      const starting = !idle.active;
      const frame = idle.advance(0.02, perch);
      if (starting && frame) {
        actions.push(frame.action);
        if (frame.action === 'preen') sides.push(frame.side);
        if (frame.action === 'watch') expect(hop).not.toHaveBeenCalled();
      }
      if (sides.length === 2) break;
    }
    expect(actions).toEqual(['preen', 'doze', 'stretch', 'watch', 'preen']);
    expect(sides).toEqual([-1, 1]);
    expect(hop).toHaveBeenCalledOnce();
  });

  it('only reads on the book and leaves long gaps between glances', () => {
    const { advance, hop } = idleAt('book');
    expect(advance(7)?.action).toBe('read');
    expect(advance(13)).toBeUndefined();
    expect(advance(8)?.action).toBe('read');
    expect(hop).not.toHaveBeenCalled();
  });

  it('keeps fading through rapid changes of perch and never replays a cancelled hop', () => {
    const { idle, advance, hop } = idleAt('tip');
    const frame = advance(5);
    expect(frame?.action).toBe('watch');
    const weight = idle.advance(0.08, null)!.weight;
    expect(weight).toBeLessThan(1);
    expect(idle.advance(0.02, { place: 'book', hop })!.weight).toBeLessThan(weight);
    idle.advance(0.05, null);
    expect(idle.advance(0.05, null)).toBeUndefined();
    expect(advance(2)).toBeUndefined();
    expect(hop).not.toHaveBeenCalled();
  });

  it.each(['send', 'receive_text', 'receive_file'] as const)(
    'releases the precise pose under %s without touching paper timing',
    (clip) => {
      const { idle, advance } = idleAt('branch');
      const before = advance(7.5)!;
      expect(before.action).toBe('preen');
      const last = { ...before };
      const start = idle.advance(0, null);
      expect(start).toEqual(last);
      for (let i = 1; i <= 12; i++) {
        const frame = idle.advance(0.02, null);
        const pose = companionPose(clip, i * 0.02);
        if (frame) {
          expect(frame.t).toBe(last.t);
          applyIdle(pose, frame);
        }
        expect(pose.delivery).toEqual(companionPose(clip, i * 0.02).delivery);
      }
      expect(idle.active).toBe(false);
    },
  );

  it('resets to a full rest interval after sleep or reduced motion', () => {
    const { idle, advance, hop } = idleAt('tip');
    expect(advance(5)?.action).toBe('watch');
    idle.reset();
    expect(idle.active).toBe(false);
    expect(advance(3)).toBeUndefined();
    expect(hop).not.toHaveBeenCalled();
  });
});
