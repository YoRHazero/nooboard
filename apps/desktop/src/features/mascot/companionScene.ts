import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { companionPose, duration } from './companionPose';
import { flightPose, type Flight } from './perchFlight';
import type { Clip } from './motions';

export async function createCompanion(
  host: HTMLElement,
  done: (serial: number) => void,
  signal: AbortSignal,
  flight?: { readonly current: Flight },
) {
  const response = await fetch('/mascot/companion.glb', { signal });
  if (!response.ok) throw new Error('Companion unavailable');
  const { scene } = await new GLTFLoader().parseAsync(await response.arrayBuffer(), '');
  const release = () =>
    scene.traverse((object) => {
      if (object instanceof THREE.Mesh) {
        object.geometry.dispose();
        for (const material of [object.material].flat()) material.dispose();
      }
    });
  if (signal.aborted) {
    release();
    throw new DOMException('Aborted', 'AbortError');
  }
  const parts = (name: string) => scene.getObjectByName(name);
  const root = parts('Chick'),
    body = parts('Balance'),
    curl = parts('Curl');
  const joints = scene.getObjectsByProperty('type', 'Object3D');
  const feet = joints.filter((j) => j.name.startsWith('Foot'));
  const wings = joints.filter((j) => j.name.startsWith('Wing_joint'));
  const eyes = joints.filter((j) => j.name.startsWith('Blink'));
  if (!root || !body || !curl || wings.length !== 2 || eyes.length !== 2) {
    release();
    throw new Error('Companion model is missing pivots');
  }
  const pivots = { body, root, curl };
  const base = body.scale.clone();
  const center = body.position.y;
  const camera = new THREE.OrthographicCamera(-1.46, 1.46, 2.62, -0.12, 0.1, 20);
  camera.position.set(0, 0.54, 6);
  camera.rotation.x = -0.086;
  const sky = new THREE.HemisphereLight(0xfff8ec, 0xd4cccb, 1.94);
  const key = new THREE.DirectionalLight(0xfff5e6, 2.28);
  const rim = new THREE.DirectionalLight(0xcbdefe, 2.4);
  key.position.set(-3, 5, 4);
  rim.position.set(2, 3, -4);
  scene.add(sky, key, rim);
  let renderer: THREE.WebGLRenderer;
  try {
    renderer = new THREE.WebGLRenderer({
      alpha: true,
      antialias: true,
      powerPreference: 'low-power',
    });
  } catch (error) {
    release();
    throw error;
  }
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  host.append(renderer.domElement);
  let clip: Clip = 'idle',
    serial: number | null = null,
    raf = 0,
    last = 0,
    elapsed = 0;
  let reduced = false,
    asleep = false,
    disposed = false;
  let targetX = 0,
    targetY = 0,
    lookX = 0,
    lookY = 0;
  function pointer(event: PointerEvent) {
    if (asleep || reduced || event.pointerType === 'touch') return;
    const rect = host.getBoundingClientRect();
    targetX = Math.tanh((event.clientX - rect.left - rect.width / 2) / 200);
    targetY = Math.tanh((event.clientY - rect.top - rect.height / 2) / 220);
  }
  const resetGaze = () => {
    targetX = targetY = 0;
  };
  let travelling = false;
  function draw() {
    const pose = companionPose(clip, reduced ? (clip === 'paused' ? duration.paused : 0) : elapsed);
    // The sleeping bird rides the sheet without flapping, even if pause arrives mid-flight.
    const travel = flightPose(
      !reduced && flight && clip !== 'paused' ? flight.current : { phase: 0, velocity: 0 },
    );
    travelling = travel.weight > 0;
    const gaze = !travelling && !reduced && (clip === 'idle' || clip === 'offline');
    lookX += ((gaze ? targetX : 0) - lookX) * 0.23;
    lookY += ((gaze ? targetY : 0) - lookY) * 0.23;
    const { body, root, curl } = pivots;
    // Overlay travel on the rig, keeping receipt timing and eye expressions independent.
    const rest = 1 - travel.weight;
    const stretch = pose.stretch * rest - 0.095 * travel.crouch + 0.035 * travel.lift;
    root.position.y = pose.height * rest;
    root.rotation.y = (-0.17 + pose.yaw + lookX * 0.34) * rest + 0.94 * travel.heading;
    body.scale.set(base.x * (1 - stretch * 0.48), base.y * (1 + stretch), base.z);
    body.position.y = center + 0.73 * stretch;
    body.rotation.set(
      (pose.pitch + lookY * 0.14) * rest + 0.12 * travel.crouch,
      0,
      (0.075 + pose.tilt) * rest - 0.14 * travel.heading,
    );
    curl.rotation.z = pose.curl * rest + travel.curl;
    for (const wing of wings)
      wing.rotation.z = Math.sign(wing.position.x) * (0.04 + pose.wing * rest + travel.wing);
    for (const foot of feet) foot.rotation.x = 0.48 * travel.lift;
    for (const eye of eyes) eye.scale.y = 1.035 * pose.eyes;
    host.style.setProperty('--ground', String(0.95 - root.position.y * 2.4));
    renderer.render(scene, camera);
  }
  function schedule() {
    if (
      raf ||
      disposed ||
      asleep ||
      document.hidden ||
      reduced ||
      (clip === 'paused' && elapsed >= duration.paused)
    )
      return;
    raf = requestAnimationFrame(tick);
  }
  function tick(now: number) {
    raf = 0;
    const delta = now - last;
    if (
      travelling ||
      flight?.current.velocity ||
      delta >= (serial === null && clip !== 'paused' ? 50 : 1000 / 45)
    ) {
      elapsed += Math.min(0.08, delta / 1000);
      last = now;
      draw();
      if (serial !== null && elapsed >= duration[clip]) {
        const id = serial;
        serial = null;
        done(id);
      }
    }
    schedule();
  }
  function resize() {
    if (host.clientWidth && host.clientHeight) {
      renderer.setSize(host.clientWidth, host.clientHeight, false);
      draw();
    }
  }
  function theme() {
    const dark = getComputedStyle(host).colorScheme === 'dark';
    renderer.toneMappingExposure = dark ? 0.97 : 1.15;
    rim.intensity = dark ? 3 : 2.4;
    draw();
  }
  function sleep() {
    asleep = true;
    cancelAnimationFrame(raf);
    raf = 0;
    resetGaze();
  }
  function wake() {
    asleep = false;
    last = performance.now();
    schedule();
  }
  function finishStill() {
    if (reduced && serial !== null) {
      const id = serial;
      serial = null;
      queueMicrotask(() => {
        if (!disposed) done(id);
      });
    }
  }
  function play(next: Clip, id: number | null) {
    clip = next;
    serial = id;
    elapsed = 0;
    last = performance.now();
    draw();
    finishStill();
    schedule();
  }
  const resizeObserver = new ResizeObserver(resize);
  resizeObserver.observe(host);
  window.addEventListener('pointermove', pointer);
  document.addEventListener('pointerleave', resetGaze);
  resize();
  theme();
  return {
    play,
    sleep,
    wake,
    theme,
    setReduced(value: boolean) {
      if (reduced === value) return;
      reduced = value;
      if (value) {
        lookX = lookY = 0;
        cancelAnimationFrame(raf);
        raf = 0;
      }
      draw();
      finishStill();
      schedule();
    },
    seekPreview(progress: number) {
      elapsed = progress * duration[clip];
      draw();
    },
    dispose() {
      disposed = true;
      sleep();
      resizeObserver.disconnect();
      window.removeEventListener('pointermove', pointer);
      document.removeEventListener('pointerleave', resetGaze);
      release();
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement.remove();
    },
  };
}
