import type { ContentKind } from '../../shared/contracts.generated';
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { carrying, companionPose, duration, slotOpening } from './companionPose';
import { bindCompanion } from './companionRig';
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
  const camera = new THREE.OrthographicCamera(-4.38, 1.46, 2.62, -0.12, 0.1, 20);
  camera.position.set(0, 0.54, 6);
  camera.rotation.x = -0.086;
  const sky = new THREE.HemisphereLight(0xfff8ec, 0xd4cccb, 1.94);
  const key = new THREE.DirectionalLight(0xfff5e6, 2.28);
  const rim = new THREE.DirectionalLight(0xcbdefe, 2.4);
  key.position.set(-3, 5, 4);
  rim.position.set(2, 3, -4);
  scene.add(sky, key, rim);
  let renderer: THREE.WebGLRenderer;
  let poseRig: ReturnType<typeof bindCompanion>;
  try {
    poseRig = bindCompanion(scene);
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
  function draw() {
    const pose = companionPose(clip, reduced ? (clip === 'paused' ? duration.paused : 0) : elapsed);
    // A manual send may preempt the copy nod halfway down.
    if (!reduced && glancePitch && elapsed < 0.15) {
      pose.pitch = THREE.MathUtils.lerp(
        glancePitch,
        pose.pitch,
        THREE.MathUtils.smoothstep(elapsed, 0, 0.15),
      );
    }
    // The sleeping bird rides the sheet without flapping, even if pause arrives mid-flight.
    const travel = flightPose(
      !reduced && flight && clip !== 'paused' ? flight.current : { phase: 0, velocity: 0 },
    );
    travelling = travel.weight > 0;
    const gaze = !travelling && !reduced && (clip === 'idle' || clip === 'offline');
    lookX += ((gaze ? targetX : 0) - lookX) * 0.23;
    lookY += ((gaze ? targetY : 0) - lookY) * 0.23;
    if (travelling) interruptAt ??= elapsed;
    const visibility =
      interruptAt === undefined
        ? 1
        : 1 - THREE.MathUtils.smoothstep(elapsed - interruptAt, 0, 0.11);
    const height = poseRig(pose, travel, lookX, lookY, reduced ? 0 : visibility, contentKind);
    host.style.setProperty('--ground', String(0.95 - height * 2.4));
    const opening = reduced ? 0 : slotOpening(pose.delivery) * visibility;
    host.style.setProperty('--slot', String(opening));
    host.toggleAttribute(
      'data-carrying',
      !reduced && visibility > 0 && carrying(clip, pose.delivery),
    );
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
      delta >= (serial === null && clip !== 'paused' ? 50 : 1000 / 65)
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
      renderer.setSize(2 * host.clientWidth, host.clientHeight, false);
      draw();
    }
  }
  function theme() {
    const dark = getComputedStyle(host).colorScheme === 'dark';
    renderer.toneMappingExposure = dark ? 0.92 : 1.15;
    sky.color.setHex(dark ? 0xc1d9ff : 0xfff8ec);
    sky.groundColor.setHex(dark ? 0x859dc2 : 0xd4cccb);
    key.color.setHex(dark ? 0xeef1ff : 0xfff5e6);
    rim.intensity = dark ? 3.3 : 2.4;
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
