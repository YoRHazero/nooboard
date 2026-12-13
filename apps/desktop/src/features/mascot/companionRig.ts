import type { ContentKind } from '../../shared/contracts.generated';
import * as THREE from 'three';
import type { companionPose } from './companionPose';
import type { flightPose } from './perchFlight';
import { createLetter } from './letter';

function shape(mesh: THREE.Mesh, name: string) {
  const index = mesh.morphTargetDictionary?.[name];
  const weights = mesh.morphTargetInfluences;
  if (index === undefined || !weights) throw new Error(`Missing ${mesh.name} shape: ${name}`);
  return (value: number) => {
    weights[index] = THREE.MathUtils.clamp(value, 0, 1);
  };
}

// Resolve the Blender controls once. Each frame starts at the authored rest
// pose, so reversing a flight or cancelling a handoff never accumulates drift.
export function bindCompanion(scene: THREE.Group, gaze = new THREE.Vector2()) {
  function part(name: string) {
    const node = scene.getObjectByName(name);
    if (!node) throw new Error(`Missing Cotton pivot: ${name}`);
    return node;
  }
  function joint(name: string) {
    const node = part(name);
    if (!(node instanceof THREE.Bone)) throw new Error(`Missing Cotton bone: ${name}`);
    return node;
  }
  const root = part('Chick'),
    breast = joint('Breast'),
    head = joint('Head');
  const face = part('Face'),
    curl = part('Curl'),
    tail = part('Tail_fan');
  const down = part('Silhouette'),
    beak = part('Beak'),
    lower = part('Underbill');
  if (!(beak instanceof THREE.Mesh) || !(down instanceof THREE.SkinnedMesh)) {
    throw new Error('Missing Cotton beak or skin');
  }
  const breath = shape(down, 'Breath'),
    cushion = shape(down, 'Cushion'),
    cheeks = shape(down, 'Cheeks');
  const neck = head.position.clone();
  const sides = ['', '001'].map((suffix, i) => {
    const blink = part('Blink' + suffix);
    const eye = blink.children.find((node) => node.name.startsWith('Eye'));
    if (!(eye instanceof THREE.Mesh)) throw new Error('Missing Cotton eye');
    const wing = joint('Wing_joint' + suffix);
    const foot = part('Foot' + suffix);
    return {
      sign: i === 0 ? -1 : 1,
      wing,
      shoulder: wing.position.clone(),
      wrist: joint(i === 0 ? 'WristL' : 'WristR'),
      foot,
      toes: foot.position.clone(),
      blink,
      socket: blink.position.clone(),
      close: shape(eye, 'Closed'),
      glints: blink.children
        .filter((node) => node.name.startsWith('Spark'))
        .map((node) => ({ node, y: node.position.y })),
    };
  });
  const letter = createLetter(beak);
  scene.add(letter.mesh);

  return function poseRig(
    pose: ReturnType<typeof companionPose>,
    travel: ReturnType<typeof flightPose>,
    lookX: number,
    lookY: number,
    visibility: number,
    kind?: ContentKind,
  ) {
    const rest = 1 - travel.weight;
    const seated = travel.position;
    const stretch =
      pose.stretch * rest - 0.126 * travel.crouch - 0.058 * seated + 0.035 * travel.lift;
    const sink = THREE.MathUtils.clamp(-stretch / 0.168, 0, 1);
    const rise = Math.max(0, stretch);
    const pitch = pose.pitch * rest + 0.15 * travel.crouch + 0.058 * seated;
    const lean = pose.tilt * rest - 0.14 * travel.heading + 0.091 * travel.wobble;
    const yaw = pose.yaw * rest;

    // A glance turns only the head. For a full turn the feet and chest follow.
    root.position.y = pose.height * rest;
    root.rotation.y = -0.27 * rest + yaw * 0.62 + 0.89 * travel.heading;
    breast.rotation.set(pitch * 0.54, 0, 0.023 * rest + lean * 0.38);
    head.rotation.set(
      pitch * 0.54 + lookY * 0.18 * rest,
      yaw * 0.38 + lookX * 0.38 * rest + 0.06 * travel.heading,
      0.035 * rest + lean * 0.67,
      'YXZ',
    );
    // Cushion shifts the crown by 0.159 units at full compression.
    // The face socket follows that displacement in the head's local frame.
    head.position.y = neck.y + rise;
    head.position.z = neck.z + pitch * 0.125;
    face.position.y = -0.159 * sink;
    cushion(sink);
    breath(rise * 16 + sink * 0.16);
    cheeks(0.72 * sink + 0.3 * Math.abs(lean) + 0.22 * (1 - pose.eyes));
    curl.rotation.z = pose.curl * rest + travel.curl;
    tail.rotation.x = -0.4 * pitch + 0.24 * travel.lift + 0.19 * travel.wobble + 0.12 * sink;
    const flap = pose.wing * rest + travel.wing;
    const closed = 1 - THREE.MathUtils.smoothstep(pose.eyes, 0.06, 1);
    for (const { sign, wing, shoulder, wrist, foot, toes, blink, socket, close, glints } of sides) {
      wing.position.copy(shoulder);
      wing.position.y += rise * 0.56 - sink * 0.112;
      wing.position.x += sign * (0.034 * sink + 0.012 * rise);
      wing.rotation.set(0.11 * flap, -sign * 0.4 * flap, sign * flap * 0.84);
      wrist.rotation.set(
        -0.14 * flap,
        -sign * 0.27 * flap,
        sign * (0.28 * flap + 0.15 * travel.wobble),
      );
      // On the book edge the toes hang forward. Tuck them beneath the
      // down when sleeping, leaving contact with the branch intact.
      foot.position.copy(toes);
      foot.position.z += 0.092 * seated - 0.13 * pose.tuck;
      foot.position.x -= sign * 0.073 * pose.tuck;
      foot.position.y -= 0.026 * seated;
      foot.rotation.x = 0.48 * travel.lift + (0.19 + sign * 0.11 * pose.swing) * seated;
      blink.position.copy(socket);
      const dart = (1 - closed) * rest;
      blink.position.x += 0.023 * gaze.x * dart;
      blink.position.y -= 0.017 * gaze.y * dart;
      blink.position.z -= 0.01 * sign * gaze.x * dart;
      close(closed);
      for (const { node, y } of glints) {
        node.visible = closed < 0.8;
        node.position.y = y * (1 - closed);
        node.scale.setScalar(1 - closed);
      }
    }
    const delivery = pose.delivery;
    const separation = delivery ? delivery.sheet + delivery.air : 0;
    lower.rotation.x = delivery
      ? visibility * (0.1 + 0.26 * 4 * separation * (1 - separation)) * (1 - separation)
      : 0;
    letter.place(delivery, visibility, kind);
    return root.position.y;
  };
}
