import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { companionPose, duration } from './companionPose';
import { motions } from './motions';

it('exports only the bird with all runtime pivots', async () => {
  const bytes = readFileSync(new URL('../../../public/mascot/companion.glb', import.meta.url));
  const { scene } = await new GLTFLoader().parseAsync(Uint8Array.from(bytes).buffer, '');
  expect(scene.children.map((node) => node.name)).toEqual(['Chick']);
  for (const name of ['Balance', 'Curl', 'Blink', 'Blink001', 'Wing_joint', 'Wing_joint001']) {
    expect(scene.getObjectByName(name)).toBeDefined();
  }
});
it.each(motions)('%s keeps its feet above the rim and returns to a planted pose', (clip) => {
  for (let frame = 0; frame <= 60; frame++) {
    const pose = companionPose(clip, (duration[clip] * frame) / 60);
    expect(Object.values(pose).every(Number.isFinite)).toBe(true);
    expect(pose.height).toBeGreaterThanOrEqual(0);
    expect(pose.eyes).toBeGreaterThan(0);
  }
  expect(companionPose(clip, duration[clip]).height).toBe(0);
});
it('distinguishes pausing, a gesture and the actual delivery result', () => {
  expect(companionPose('paused', duration.paused).eyes).toBeLessThan(0.1);
  expect(companionPose('resume', duration.resume).eyes).toBe(1);
  expect(companionPose('send', duration.send * 0.45).height).toBeGreaterThan(0.2);
  expect(companionPose('success', duration.success / 2).pitch).toBeGreaterThan(0.2);
  expect(companionPose('error', duration.error / 2).tilt).toBeLessThan(-0.2);
});
