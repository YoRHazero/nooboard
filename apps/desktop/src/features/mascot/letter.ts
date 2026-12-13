import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import type { ContentKind } from '../../shared/contracts.generated';
import type { LetterPose } from './companionPose';

// Mesh vertices are in the beak's local coordinate system, not the bird's screen bounds.
export function beakTip(beak: THREE.Mesh) {
  const vertices = beak.geometry.getAttribute('position');
  let tip = 0;
  for (let i = 1; i < vertices.count; i++) {
    if (vertices.getZ(i) > vertices.getZ(tip)) tip = i;
  }
  return new THREE.Vector3().fromBufferAttribute(vertices, tip);
}

function stationery() {
  const paper = new THREE.Group();
  const stock = new THREE.MeshStandardMaterial({ color: 0x89b6d5, roughness: 0.78 });
  const ivory = new THREE.MeshStandardMaterial({
    color: 0xfff6df,
    roughness: 0.75,
  });
  const crease = new THREE.MeshStandardMaterial({
    color: 0x426582,
    roughness: 0.75,
  });
  const gold = new THREE.MeshStandardMaterial({ color: 0xcb8134, roughness: 0.4, metalness: 0.14 });
  // Local origin is the top edge, just inside the right corner.
  const face = new THREE.Mesh(new RoundedBoxGeometry(0.84, 0.51, 0.035, 2, 0.016), stock);
  face.position.set(-0.37, -0.255, 0);
  paper.add(face);
  function fold(y: number, z: number, material: THREE.Material) {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute(
      'position',
      new THREE.Float32BufferAttribute(
        [-0.778, -0.015, 0.018, -0.37, y, z, 0.038, -0.015, 0.018],
        3,
      ),
    );
    geometry.computeVertexNormals();
    paper.add(new THREE.Mesh(geometry, material));
  }
  fold(-0.325, 0.028, crease);
  fold(-0.279, 0.048, ivory);
  const seal = new THREE.Mesh(new THREE.CylinderGeometry(0.063, 0.065, 0.019, 24), gold);
  seal.rotation.x = Math.PI / 2;
  seal.position.set(-0.37, -0.265, 0.053);
  paper.add(seal);
  paper.name = 'Envelope';
  // A small contact print or a tabbed file jacket, without sampling private content.
  function panel(
    holder: THREE.Group,
    w: number,
    h: number,
    x: number,
    y: number,
    z: number,
    material: THREE.Material,
  ) {
    const box = new THREE.Mesh(new RoundedBoxGeometry(w, h, 0.026, 1, 0.011), material);
    box.position.set(x, y, z);
    holder.add(box);
  }
  const folder = new THREE.Group();
  folder.name = 'Files';
  panel(folder, 0.82, 0.43, -0.37, -0.214, 0, crease);
  panel(folder, 0.3, 0.12, -0.605, 0.014, 0, crease);
  panel(folder, 0.74, 0.416, -0.37, -0.24, 0.027, ivory);
  panel(folder, 0.85, 0.363, -0.37, -0.294, 0.056, stock);
  panel(folder, 0.22, 0.042, -0.587, -0.212, 0.081, ivory);
  const photo = new THREE.Group();
  photo.name = 'Image';
  panel(photo, 0.76, 0.55, -0.33, -0.275, 0, ivory);
  panel(photo, 0.67, 0.39, -0.33, -0.244, 0.025, stock);
  const peak = new THREE.BufferGeometry();
  peak.setAttribute(
    'position',
    new THREE.Float32BufferAttribute(
      [
        -0.66, -0.435, 0.041, -0.22, -0.435, 0.041, -0.44, -0.144, 0.041, -0.42, -0.435, 0.041, 0,
        -0.435, 0.041, -0.21, -0.223, 0.041,
      ],
      3,
    ),
  );
  peak.computeVertexNormals();
  photo.add(new THREE.Mesh(peak, crease));
  const sun = seal.clone();
  sun.position.set(-0.16, -0.14, 0.046);
  photo.add(sun);
  return { paper, photo, folder };
}

export interface LetterBounds {
  right: number;
  pegX: number;
  pegY: number;
}

export function createLetter(
  beak: THREE.Mesh,
  bounds: LetterBounds = { right: 3.65, pegX: -1.03, pegY: 0.22 },
) {
  const mesh = new THREE.Group();
  const { paper, photo, folder } = stationery();
  mesh.add(paper, photo, folder);
  mesh.name = 'Letter';
  mesh.visible = false;
  const contact = beakTip(beak);
  const edge = new THREE.Vector3(-1.03, 0.22, 1.22);
  const drift = new THREE.Vector3();
  const sky = new THREE.Vector3(3.28, 4.77, 1.22);
  function place(delivery: LetterPose | undefined, visibility: number, kind?: ContentKind) {
    mesh.visible = false;
    if (!delivery || visibility <= 0) return;
    const { air, sheet, roll, incoming } = delivery;
    if (incoming && air === 1) return;
    const size =
      visibility *
      (incoming ? 1.12 : 1 - THREE.MathUtils.smoothstep(air, 0.5, 1)) *
      (1 - THREE.MathUtils.smoothstep(sheet, incoming ? 0.61 : 0.14, 1));
    if (size < 0.01 || sheet >= 1) return;
    mesh.visible = true;
    paper.visible = !kind;
    photo.visible = kind === 'Image';
    folder.visible = kind === 'Files';
    // The grip follows the fully posed hierarchy, including scale and head tilt.
    beak.localToWorld(mesh.position.copy(contact));
    // Incoming mail offers its left corner. Keep the same pivot after the bite.
    const offset = incoming ? 0.74 : 0;
    paper.position.x = folder.position.x = offset;
    photo.position.x = incoming ? 0.66 : 0;
    mesh.scale.setScalar(size);
    if (incoming) {
      const u = 1 - air;
      const wave = Math.sin(u * Math.PI * 2);
      const loose = 1 - THREE.MathUtils.smoothstep(u, 0.78, 1);
      if (air) {
        // Until the final reach, only the gust drives the trajectory. A duck,
        // a blink or a wing beat must not tow the free end of the letter.
        drift.set(
          1.01 + (bounds.right - 0.74) * air ** 1.35 + 0.12 * wave,
          2.41 + 0.93 * air - 0.39 * wave * Math.sin(Math.PI * u),
          1.12 + 0.18 * wave,
        );
        mesh.position.lerp(drift, loose);
      } else if (sheet) {
        drift.set(bounds.pegX, bounds.pegY, 1.22);
        mesh.position.lerp(drift, sheet);
        mesh.position.y += 0.26 * Math.sin(Math.PI * sheet);
      }
      mesh.rotation.set(
        -0.64 + loose * (0.52 + 0.42 * wave),
        0.115 - loose * (0.24 + 0.38 * Math.sin(3 * Math.PI * u)),
        roll + loose * (0.39 * Math.sin(3.5 * Math.PI * u - 0.3)),
        'YXZ',
      );
      return;
    }
    if (air) {
      mesh.position.lerp(sky, air);
      mesh.position.x += 0.18 * Math.sin(2 * Math.PI * air);
    } else if (sheet) {
      mesh.position.lerp(edge, sheet);
      mesh.position.y += 0.11 * Math.sin(Math.PI * sheet);
    }
    mesh.rotation.set(
      -0.28 - 0.19 * sheet + 0.43 * air,
      0.18 + 0.34 * THREE.MathUtils.smoothstep(mesh.position.x, -0.2, 0.65),
      roll - 0.4 * air + 0.12 * Math.sin(Math.PI * 2 * air),
      'YXZ',
    );
  }
  return { mesh, place };
}
