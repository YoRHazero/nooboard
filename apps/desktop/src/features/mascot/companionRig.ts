import type { ContentKind } from '../../shared/contracts.generated';
import * as THREE from 'three';
import type { companionPose } from './companionPose';
import type { flightPose } from './perchFlight';
import { createLetter } from './letter';

// Bind once. Every attachment reads the same world matrices used for this frame.
export function bindCompanion(scene: THREE.Group) {
  const parts = (name: string) => scene.getObjectByName(name);
  const root = parts('Chick'),
    body = parts('Balance'),
    curl = parts('Curl'),
    beak = parts('Beak');
  const joints = scene.getObjectsByProperty('type', 'Object3D');
  const feet = joints.filter((j) => j.name.startsWith('Foot'));
  const wings = joints.filter((j) => j.name.startsWith('Wing_joint'));
  const eyes = joints.filter((j) => j.name.startsWith('Blink'));
  if (
    !root ||
    !body ||
    !curl ||
    !(beak instanceof THREE.Mesh) ||
    wings.length !== 2 ||
    eyes.length !== 2
  ) {
    throw new Error('Companion model is missing pivots');
  }
  const letter = createLetter(beak);
  scene.add(letter.mesh);
  const pivots = { body, root, curl };
  // Round out the compressed rest pose while keeping the belly above the feet.
  body.scale.x *= 0.95;
  body.scale.y *= 1.08;
  body.position.y += 0.06;
  curl.scale.multiplyScalar(1.18);
  const base = body.scale.clone();
  const center = body.position.y;

  return function poseRig(
    pose: ReturnType<typeof companionPose>,
    travel: ReturnType<typeof flightPose>,
    lookX: number,
    lookY: number,
    visibility: number,
    kind?: ContentKind,
  ) {
    const { body, root, curl } = pivots;
    // Overlay travel on the rig, keeping receipt timing and eye expressions independent.
    const rest = 1 - travel.weight;
    const stretch =
      pose.stretch * rest - 0.126 * travel.crouch - 0.058 * travel.position + 0.035 * travel.lift;
    root.position.y = pose.height * rest;
    root.rotation.y = (-0.17 + pose.yaw + lookX * 0.34) * rest + 0.94 * travel.heading;
    body.scale.set(base.x * (1 - stretch * 0.48), base.y * (1 + stretch), base.z);
    body.position.y = center + 0.73 * stretch;
    body.rotation.set(
      (pose.pitch + lookY * 0.14) * rest + 0.15 * travel.crouch + 0.058 * travel.position,
      0,
      (0.075 + pose.tilt) * rest - 0.14 * travel.heading + 0.091 * travel.wobble,
    );
    curl.rotation.z = pose.curl * rest + travel.curl;
    for (const wing of wings)
      wing.rotation.z = Math.sign(wing.position.x) * (0.04 + pose.wing * rest + travel.wing);
    for (const foot of feet) foot.rotation.x = 0.48 * travel.lift - 0.38 * travel.position;
    for (const eye of eyes) eye.scale.y = 1.035 * pose.eyes;

    letter.place(pose.delivery, visibility, kind);
    return root.position.y;
  };
}
