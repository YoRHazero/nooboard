// The key and the feet share one vertical displacement, in units of a 72px key.
export interface Spring {
  depth: number;
  velocity: number;
}
export function stepSupport(state: Spring, target: number, elapsed: number): Spring {
  // Exact solution for an underdamped spring. Keep the landing stable across frame rates.
  const t = Math.min(0.1, Math.max(0, elapsed / 1000));
  const decay = 16,
    frequency = 24;
  const x = state.depth - target,
    v = state.velocity;
  const c = Math.cos(frequency * t),
    s = Math.sin(frequency * t),
    a = Math.exp(-decay * t);
  return {
    depth: target + a * (x * c + ((v + decay * x) * s) / frequency),
    velocity: a * (v * c - ((decay * v + (decay ** 2 + frequency ** 2) * x) * s) / frequency),
  };
}
export function keyOutline(depth: number) {
  const y = (4 + depth).toFixed(2);
  return `M34 4 C82 4 102 ${y} 150 ${y} S218 4 266 4 C306 4 306 68 266 68 H34 C-6 68 -6 4 34 4Z`;
}

export function createSupport() {
  let foot: HTMLElement | null = null;
  let key: SVGSVGElement | null = null;
  let spring: Spring = { depth: 6, velocity: 0 };
  let frame = 0,
    last = 0,
    load = 6,
    pressed = false,
    reduced = false;
  const draw = () => {
    const d = spring.depth;
    foot?.style.setProperty('--depth', String(d / 72));
    if (key) {
      key.querySelector('path')?.setAttribute('d', keyOutline(d));
      key.parentElement?.style.setProperty('--depth', String(d / 72));
    }
  };
  const tick = (now: number) => {
    frame = 0;
    const target = load + (pressed ? 7 : 0);
    spring = stepSupport(spring, target, now - last);
    last = now;
    if (
      reduced ||
      document.hidden ||
      (Math.abs(spring.depth - target) < 0.015 && Math.abs(spring.velocity) < 0.25)
    ) {
      spring = { depth: target, velocity: 0 };
    } else frame = requestAnimationFrame(tick);
    draw();
  };
  function schedule() {
    if (frame || !foot) return;
    last = performance.now();
    if (reduced) tick(last);
    else frame = requestAnimationFrame(tick);
  }
  return {
    bindKey(element: SVGSVGElement | null) {
      key = element;
      pressed = false;
      draw();
      schedule();
    },
    bindFoot(element: HTMLElement | null) {
      foot = element;
      cancelAnimationFrame(frame);
      frame = 0;
      if (element) {
        draw();
        schedule();
      }
    },
    load(force: number) {
      if (force === load) return;
      load = force;
      schedule();
    },
    press(active: boolean) {
      if (active === pressed) return;
      // Preserve a short tap even if down and up land in the same frame.
      if (active && !reduced) spring.velocity += 110;
      pressed = active;
      schedule();
    },
    motion(animate: boolean) {
      reduced = !animate;
      schedule();
    },
  };
}
export type Support = ReturnType<typeof createSupport>;
