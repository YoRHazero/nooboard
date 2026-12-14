import type { ContentKind } from '../../shared/contracts.generated';
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { carrying, companionPose, duration, sillPose, slotOpening } from './companionPose';
import { createIdleBehavior, applyIdle, type IdlePerch } from './idleBehavior';
import { bindCompanion } from './companionRig';
import { flightPose, type Flight } from './perchFlight';
import { createWelcome, type Arrival } from './welcome';
import type { Clip } from './motions';

export interface CompanionSupport {
  load(force: number, opening: number, gust: number): void;
  pegBounds(): DOMRect | undefined;
  arrive(pose: Arrival | null): void;
}

export async function createCompanion(
  host: HTMLElement,
  done: (serial: number) => void,
  signal: AbortSignal,
  flight?: { readonly current: Flight },
  support?: CompanionSupport,
  perch?: { readonly current: IdlePerch | null },
  entry?: { startedAt: number; welcome(): boolean },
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
  const bounds = { right: camera.right, pegX: -1.03, pegY: 0.22 };
  const eyes = new THREE.Vector2();
  let renderer: THREE.WebGLRenderer;
  let poseRig: ReturnType<typeof bindCompanion>;
  try {
    poseRig = bindCompanion(scene, eyes, bounds);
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
  let sill: false | 'sill' | 'wire' = false;
  let sillTime = 0;
  let targetX = 0,
    targetY = 0,
    lookX = 0,
    lookY = 0;
  function pointer(event: PointerEvent) {
    if (asleep || reduced || sill || event.pointerType === 'touch') return;
    const rect = host.getBoundingClientRect();
    targetX = Math.tanh((event.clientX - rect.left - rect.width / 2) / 200);
    targetY = Math.tanh((event.clientY - rect.top - rect.height / 2) / 220);
  }
  const resetGaze = () => {
    targetX = targetY = 0;
  };
  function resetAttention() {
    idle.reset();
    resetGaze();
    eyes.set(0, 0);
    lookX = lookY = 0;
  }
  let contentKind: ContentKind | undefined;
  let travelling = false;
  let interruptAt: number | undefined;
  let glancePitch = 0;
  const idle = createIdleBehavior();
  let expanded = false;
  let arrival = entry?.welcome() ? createWelcome(entry.startedAt, performance.now()) : null;
  function endArrival() {
    if (arrival === null) return;
    arrival = null;
    support?.arrive(null);
  }
  function draw(dt = 0) {
    if (asleep || disposed) return;
    const interactive = !sill && !reduced;
    if (sill) sillTime += dt;
    let pose = sill
      ? sillPose(reduced ? 0 : sillTime, sill === 'wire')
      : companionPose(clip, reduced ? (clip === 'paused' ? duration.paused : 0) : elapsed);
    // A manual send may preempt the copy nod halfway down.
    if (interactive && glancePitch && elapsed < 0.15) {
      pose.pitch = THREE.MathUtils.lerp(
        glancePitch,
        pose.pitch,
        THREE.MathUtils.smoothstep(elapsed, 0, 0.15),
      );
    }
    // Keep the sleeping pose when pause arrives mid-flight. The support still unloads.
    const travel = flightPose(
      interactive && flight && clip !== 'paused' ? flight.current : { phase: 0, velocity: 0 },
    );
    travelling = travel.weight > 0;
    const resting = interactive && !travelling && (clip === 'idle' || clip === 'offline');
    let entrance: Arrival | undefined;
    if (arrival !== null) {
      if (!reduced) entrance = arrival(pose, performance.now(), !resting || !entry?.welcome());
      if (entrance) support?.arrive(entrance);
      else endArrival();
    }
    const gaze = resting && !entrance;
    const frame = idle.advance(dt, gaze ? perch?.current : null);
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
    // The book has no branch to jump from. If we leave mid-catch, fade
    // with the flight and never replay the catch when returning.
    const incoming = !!pose.delivery?.incoming;
    const show = interactive ? visibility : 0;
    if (incoming && !show) pose = companionPose('idle', 0);
    const wide = incoming && show > 0 && !flight?.current.hop?.velocity;
    if (wide !== expanded) fitCanvas(wide);
    const height = poseRig(pose, travel, lookX, lookY, show, contentKind);
    const contactWeight = entrance?.contact ?? 1;
    host.style.setProperty('--ground', String(contactWeight * (0.95 - height * 2.4)));
    const opening = slotOpening(pose.delivery) * show;
    host.toggleAttribute('data-carrying', show > 0 && carrying(clip, pose.delivery));
    const contact =
      clip === 'paused' || reduced
        ? flightPose(flight?.current ?? { phase: 0, velocity: 0 })
        : travel;
    bounce.intensity = contactWeight * (1 - contact.lift) * 0.46 * (1 - contact.position);
    const grounded =
      contactWeight * Math.max(0, 1 - height * 14 - contact.lift * 6) * (1 - contact.position);
    const weight = 6 + contact.crouch * 4 + Math.max(0, -pose.stretch - 0.012) * 27;
    support?.load(Math.round(grounded * weight * 20) / 20, opening, (pose.gust ?? 0) * show);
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
      delta >=
        (arrival === null && !idle.active && serial === null && clip !== 'paused' ? 50 : 1000 / 65)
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
  // Grow the frustum only during a catch. Keep the bird at the same CSS
  // coordinates and pixel scale even when the paper starts far off to the right.
  function fitCanvas(wide: boolean) {
    const w = host.clientWidth,
      h = host.clientHeight;
    if (!w || !h) return;
    expanded = wide;
    const canvas = renderer.domElement;
    const unitX = 2.92 / w,
      unitY = 2.74 / h;
    let left = 0.75 * w,
      right = 1.25 * w,
      below = 0;
    if (wide) {
      const rect = host.getBoundingClientRect();
      const center = rect.left + rect.width / 2;
      const peg = support?.pegBounds();
      if (peg) {
        bounds.pegX = (peg.left + peg.width * 0.46 - center) * unitX;
        bounds.pegY = (rect.bottom - (peg.top + peg.height * 0.5)) * unitY;
        left = Math.max(left, Math.ceil((1 - bounds.pegX) / unitX));
      }
      bounds.right = (window.innerWidth - center) * unitX;
      right = Math.max(right, Math.ceil(window.innerWidth - center));
      below = Math.ceil(0.72 / unitY);
    }
    camera.left = -left * unitX;
    camera.right = right * unitX;
    camera.bottom = -0.12 - below * unitY;
    camera.updateProjectionMatrix();
    canvas.style.left = wide ? w / 2 - left + 'px' : '';
    canvas.style.width = wide ? left + right + 'px' : '';
    canvas.style.height = wide ? 2 * h + below + 'px' : '';
    canvas.style.bottom = wide ? -below + 'px' : '';
    const width = left + right;
    const height = 2 * h + below;
    const ratio = renderer.getPixelRatio();
    if (canvas.width !== Math.floor(width * ratio) || canvas.height !== Math.floor(height * ratio))
      renderer.setSize(width, height, false);
  }
  function resize() {
    if (asleep || !host.clientWidth || !host.clientHeight) return;
    if (arrival !== null) support?.arrive(null);
    fitCanvas(expanded);
    draw();
  }
  // The centered workspace can stay the same width while the screen edge moves.
  function viewportResize() {
    if (expanded || arrival) resize();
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
    endArrival();
    support?.load(6, 0, 0);
    cancelAnimationFrame(raf);
    raf = 0;
    resetGaze();
  }
  function wake() {
    asleep = false;
    resize();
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
  window.addEventListener('resize', viewportResize);
  window.addEventListener('pointermove', pointer);
  document.addEventListener('pointerleave', resetGaze);
  resize();
  theme();
  return {
    play,
    sleep,
    wake,
    theme,
    setSill(value: typeof sill) {
      if (sill === value) return;
      sill = value;
      endArrival();
      resetAttention();
      draw();
    },
    setReduced(value: boolean) {
      if (reduced === value) return;
      reduced = value;
      if (value) {
        resetAttention();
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
      window.removeEventListener('resize', viewportResize);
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
