import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { carrying, companionPose, duration, slotOpening } from './companionPose';
import { motions } from './motions';
import * as THREE from 'three';
import { bindCompanion } from './companionRig';
import { flightPose } from './perchFlight';
import { beakTip } from './letter';

async function model() {
  const bytes = readFileSync(new URL('../../../public/mascot/companion.glb', import.meta.url));
  const { scene } = await new GLTFLoader().parseAsync(Uint8Array.from(bytes).buffer, '');
  return scene;
}

it('exports only the bird with all runtime pivots', async () => {
  const scene = await model();
  expect(scene.children.map((node) => node.name)).toEqual(['Chick']);
  for (const name of [
    'Beak',
    'Balance',
    'Curl',
    'Blink',
    'Blink001',
    'Wing_joint',
    'Wing_joint001',
  ]) {
    expect(scene.getObjectByName(name)).toBeDefined();
  }
});
it.each(motions)('%s keeps its feet above the rim and returns to a planted pose', (clip) => {
  for (let frame = 0; frame <= 60; frame++) {
    const pose = companionPose(clip, (duration[clip] * frame) / 60);
    const { delivery, ...rig } = pose;
    expect([...Object.values(rig), ...Object.values(delivery ?? {})].every(Number.isFinite)).toBe(
      true,
    );
    expect(pose.height).toBeGreaterThanOrEqual(0);
    expect(pose.eyes).toBeGreaterThan(0);
  }
  expect(companionPose(clip, duration[clip]).height).toBe(0);
});
it('distinguishes pausing, a gesture and the actual delivery result', () => {
  expect(companionPose('paused', duration.paused).eyes).toBeLessThan(0.1);
  expect(companionPose('resume', duration.resume).eyes).toBe(1);
  expect(companionPose('hop', duration.hop * 0.45).height).toBeGreaterThan(0.2);
  expect(companionPose('success', duration.success / 2).pitch).toBeGreaterThan(0.2);
  expect(companionPose('error', duration.error / 2).tilt).toBeLessThan(-0.2);
});

const perched = flightPose({ phase: 0, velocity: 0 });
it.each(['send', 'receive_text', 'receive_file'] as const)(
  '%s holds the paper in world space and releases it without a jump',
  async (clip) => {
    const scene = await model();
    const apply = bindCompanion(scene);
    const letter = scene.getObjectByName('Letter')!;
    const beak = scene.getObjectByName('Beak') as THREE.Mesh;
    const tip = beakTip(beak);
    const previous = new THREE.Vector3();
    let grips = 0;
    let maxStep = 0;
    let wasVisible = false;
    for (let frame = 0; frame <= 180; frame++) {
      const pose = companionPose(clip, (duration[clip] * frame) / 180);
      apply(pose, perched, 0, 0, 1, clip === 'receive_file' ? 'Files' : undefined);
      if (frame === 0 || frame === 180) expect(letter.visible).toBe(false);
      if (wasVisible && letter.visible)
        maxStep = Math.max(maxStep, letter.position.distanceTo(previous));
      wasVisible = letter.visible;
      previous.copy(letter.position);
      if (pose.delivery?.air === 0 && pose.delivery.sheet === 0) {
        grips++;
        expect(letter.visible).toBe(true);
        expect(beak.localToWorld(tip.clone()).distanceTo(letter.position)).toBeLessThan(1e-6);
        expect(pose.height).toBe(0);
      }
    }
    expect(grips).toBeGreaterThan(50);
    expect(maxStep).toBeLessThan(0.11);
  },
);
it.each(['send', 'receive_text', 'receive_file'] as const)(
  '%s opens the contact slot only while the letter crosses its edge',
  (clip) => {
    const opening = (p: number) => slotOpening(companionPose(clip, p * duration[clip]).delivery);
    expect(opening(0)).toBe(0);
    expect(opening(0.165)).toBeCloseTo(clip === 'send' ? 1 : 0);
    expect(opening(0.5)).toBe(0);
    expect(opening(0.815)).toBeCloseTo(clip === 'send' ? 0 : 1);
    expect(opening(1)).toBe(0);
  },
);
it.each(['send', 'receive_text', 'receive_file'] as const)(
  '%s reveals the receipt once after the beak lets go',
  (clip) => {
    const waiting = (p: number) => carrying(clip, companionPose(clip, p * duration[clip]).delivery);
    const states = Array.from({ length: 101 }, (_, i) => waiting(i / 100));
    const land = states.indexOf(false);
    expect(land).toBeGreaterThan(clip === 'send' ? 62 : 70);
    expect(land).toBeLessThan(97);
    expect(states.slice(land).some(Boolean)).toBe(false);
    expect(carrying('idle')).toBe(false);
  },
);
it('the sender lifts from the sheet and the recipient catches before lowering', () => {
  const send = (p: number) => companionPose('send', duration.send * p);
  const receive = (p: number) => companionPose('receive_text', duration.receive_text * p);
  expect(send(0.29).pitch).toBeGreaterThan(0.45);
  expect(send(0.62).pitch).toBeLessThan(0);
  expect(send(0.75).delivery?.air).toBeGreaterThan(0);
  expect(receive(0.2).pitch).toBeLessThan(0);
  expect(receive(0.41).stretch).toBeLessThan(0);
  expect(receive(0.7).pitch).toBeGreaterThan(0.45);
  expect(receive(0.84).delivery?.sheet).toBeGreaterThan(0);
});
it('removes the letter on a navigation cut, reduced motion or reset', async () => {
  const scene = await model();
  const apply = bindCompanion(scene);
  const letter = scene.getObjectByName('Letter')!;
  const pose = companionPose('send', duration.send * 0.4);
  apply(pose, perched, -0.4, 0.1, 1);
  expect(letter.visible).toBe(true);
  apply(pose, perched, -0.4, 0.1, 0);
  expect(letter.visible).toBe(false);
  apply(pose, perched, 0, 0, 1);
  apply(companionPose('idle', 0), perched, 0, 0, 1);
  expect(letter.visible).toBe(false);
});

it('selects one prop per payload and only attaches after the model has been posed', async () => {
  const scene = await model();
  const apply = bindCompanion(scene);
  const letter = scene.getObjectByName('Letter')!;
  const beak = scene.getObjectByName('Beak') as THREE.Mesh;
  const tip = beakTip(beak);
  for (const kind of ['Image', 'Files', undefined] as const) {
    const clip = kind ? 'receive_file' : 'receive_text';
    apply(companionPose(clip, duration[clip] * 0.5), perched, 0.45, 0.2, 1, kind);
    expect(letter.children.filter((child) => child.visible).map((child) => child.name)).toEqual([
      kind ?? 'Envelope',
    ]);
    expect(beak.localToWorld(tip.clone()).distanceTo(letter.position)).toBeLessThan(1e-6);
  }
});

it.each(['send', 'receive_text', 'receive_file'] as const)(
  '%s travels between the peg and upper right canopy',
  async (clip) => {
    const scene = await model();
    const apply = bindCompanion(scene);
    const letter = scene.getObjectByName('Letter')!;
    const point = (amount: number) => {
      const pose = companionPose(clip, duration[clip] * amount);
      apply(pose, perched, 0, 0, 1);
      expect(letter.visible).toBe(true);
      return letter.position.clone();
    };
    const atPeg = point(clip === 'send' ? 0.13 : 0.84);
    const aloft = point(clip === 'send' ? 0.84 : 0.13);
    expect(atPeg.x).toBeLessThan(-0.55);
    expect(atPeg.y).toBeLessThan(0.8);
    expect(aloft.x).toBeGreaterThan(1.4);
    expect(aloft.y).toBeGreaterThan(2.62);
    expect(aloft.y).toBeLessThan(5.36);
  },
);
