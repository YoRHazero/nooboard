import type { ContentKind } from '../../shared/contracts.generated';
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { carrying, companionPose, duration, slotOpening } from './companionPose';
import { createIdleBehavior, applyIdle, type IdlePerch } from './idleBehavior';
import { bindCompanion } from './companionRig';
import { flightPose, type Flight } from './perchFlight';
import type { Clip } from './motions';

export async function createCompanion(
  host: HTMLElement,
  done: (serial: number) => void,
  signal: AbortSignal,
  flight?: { readonly current: Flight },
  onLoadChange?: (force: number, opening: number) => void,
  perch?: { readonly current: IdlePerch | null },
) {
  const response = await fetch('/mascot/companion.glb', { signal });
  if (!response.ok) throw new Error('Companion unavailable');
  const { scene } = await new GLTFLoader().parseAsync(await response.arrayBuffer(), '');
  const release = () =>
    scene.traverse((object) => {
      if (object instanceof THREE.Mesh) {
        if (object instanceof THREE.SkinnedMesh) object.skeleton.dispose();
        object.geometry.dispose();
        for (const material of [object.material].flat()) material.dispose();
      }
    });
  if (signal.aborted) {
    release();
    throw new DOMException('Aborted', 'AbortError');
  }
  const camera = new THREE.OrthographicCamera(-2.19, 3.65, 5.36, -0.12, 0.1, 20);
  camera.position.set(0, 0.54, 6);
  camera.rotation.x = -0.086;
  const sky = new THREE.HemisphereLight(0xfff8ec, 0xd5ccc3, 1.4);
  const key = new THREE.DirectionalLight(0xfff5e6, 1.86);
  // The warm light above the shoulder and green bounce from the branch share the UI palette.
  const bounce = new THREE.PointLight(0xa9d585, 1.75, 3, 2);
  bounce.position.set(0.08, -0.64, 0.26);
  const wrap = new THREE.DirectionalLight(0xffedd8, 0.87);
  wrap.position.set(-4, 0.8, 4);
  const fill = new THREE.DirectionalLight(0xe8efff, 0.78);
  fill.position.set(2, 1, 2);
  const rim = new THREE.DirectionalLight(0xdce5f0, 1.9);
  key.position.set(-3, 5, 5);
  rim.position.set(2, 3, -4);
  scene.add(sky, key, wrap, rim, bounce, fill);
  const eyes = new THREE.Vector2();
  let renderer: THREE.WebGLRenderer;
  let poseRig: ReturnType<typeof bindCompanion>;
  try {
    poseRig = bindCompanion(scene, eyes);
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
  renderer.toneMapping = THREE.NeutralToneMapping;
  // The stationery starts hidden. Compile its materials before the first handoff.
  try {
    await renderer.compileAsync(scene, camera);
    if (signal.aborted) throw new DOMException('Aborted', 'AbortError');
  } catch (error) {
    release();
    renderer.dispose();
    renderer.forceContextLoss();
    throw error;
  }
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
  let contentKind: ContentKind | undefined;
  let travelling = false;
  let interruptAt: number | undefined;
  let glancePitch = 0;
  const idle = createIdleBehavior();
  function draw(dt = 0) {
    const pose = companionPose(clip, reduced ? (clip === 'paused' ? duration.paused : 0) : elapsed);
    // A manual send may preempt the copy nod halfway down.
    if (!reduced && glancePitch && elapsed < 0.15) {
      pose.pitch = THREE.MathUtils.lerp(
        glancePitch,
        pose.pitch,
        THREE.MathUtils.smoothstep(elapsed, 0, 0.15),
      );
    }
    // Keep the sleeping pose when pause arrives mid-flight. The support still unloads.
    const travel = flightPose(
      !reduced && flight && clip !== 'paused' ? flight.current : { phase: 0, velocity: 0 },
    );
    travelling = travel.weight > 0;
    const gaze = !travelling && !reduced && (clip === 'idle' || clip === 'offline');
    const frame = idle.advance(dt, gaze && !asleep ? perch?.current : null);
    const attention = frame ? applyIdle(pose, frame) : 0;
    if (host.dataset.idle !== frame?.action) {
      if (frame) host.dataset.idle = frame.action;
      else delete host.dataset.idle;
    }
    // Eyes acquire the pointer before the heavier head catches up.
    eyes.x += ((gaze ? targetX * (1 - attention) : 0) - eyes.x) * 0.64;
    eyes.y += ((gaze ? targetY * (1 - attention) : 0) - eyes.y) * 0.64;
    lookX += (eyes.x - lookX) * 0.16;
    lookY += (eyes.y - lookY) * 0.16;
    if (travelling && flight?.current.velocity) interruptAt ??= elapsed;
    const visibility =
      travel.position === 1
        ? 0
        : interruptAt === undefined
          ? 1
          : 1 - THREE.MathUtils.smoothstep(elapsed - interruptAt, 0, 0.11);
    const height = poseRig(pose, travel, lookX, lookY, reduced ? 0 : visibility, contentKind);
    host.style.setProperty('--ground', String(0.95 - height * 2.4));
    const opening = reduced ? 0 : slotOpening(pose.delivery) * visibility;
    host.toggleAttribute(
      'data-carrying',
      !reduced && visibility > 0 && carrying(clip, pose.delivery),
    );
    const contact =
      clip === 'paused' || reduced
        ? flightPose(flight?.current ?? { phase: 0, velocity: 0 })
        : travel;
    bounce.intensity = (1 - contact.lift) * 0.46 * (1 - contact.position);
    const grounded = Math.max(0, 1 - height * 14 - contact.lift * 6) * (1 - contact.position);
    const weight = 6 + contact.crouch * 4 + Math.max(0, -pose.stretch - 0.012) * 27;
    onLoadChange?.(Math.round(grounded * weight * 20) / 20, opening);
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
    const delta = Math.max(0, now - last);
    if (
      travelling ||
      flight?.current.velocity ||
      flight?.current.hop?.velocity ||
      delta >= (!idle.active && serial === null && clip !== 'paused' ? 50 : 1000 / 65)
    ) {
      const dt = Math.min(0.08, delta / 1000);
      // A copy or send can arrive mid-hop. Finish the short hop before
      // presenting the prop, without delaying the transport or its result.
      if (!(serial !== null && flight?.current.hop?.velocity && !flight.current.velocity)) {
        elapsed += dt;
      }
      last = now;
      draw(dt);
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
      renderer.setSize(2 * host.clientWidth, 2 * host.clientHeight, false);
      draw();
    }
  }
  function theme() {
    const dark = getComputedStyle(host).colorScheme === 'dark';
    renderer.toneMappingExposure = dark ? 0.91 : 1.045;
    sky.color.setHex(dark ? 0xc1d9ff : 0xfff8ec);
    sky.groundColor.setHex(dark ? 0xa2b0cf : 0xc6bfb6);
    key.color.setHex(dark ? 0xeef1ff : 0xfff5e6);
    wrap.color.setHex(dark ? 0xcadfff : 0xffedd8);
    rim.intensity = dark ? 2.75 : 1.9;
    draw();
  }
  function sleep() {
    asleep = true;
    idle.reset();
    delete host.dataset.idle;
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
  function play(next: Clip, id: number | null, kind?: ContentKind) {
    glancePitch =
      clip === 'capture' && serial !== null && id !== null ? companionPose(clip, elapsed).pitch : 0;
    contentKind = next === 'receive_file' ? (kind ?? 'Files') : undefined;
    interruptAt = flight?.current.velocity ? -0.11 : undefined;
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
        idle.reset();
        eyes.set(0, 0);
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
      host.removeAttribute('data-carrying');
      renderer.domElement.remove();
    },
  };
}
