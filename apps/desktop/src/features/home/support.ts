// The branch, feet and swinging sign all respond to the same spring.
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
export function createSupport() {
  let foot: HTMLElement | null = null;
  let sheet: HTMLElement | null = null;
  let canopy: HTMLElement | null = null;
  let peg: HTMLElement | null = null;
  let gust = 0;
  let opening = 0;
  let spring: Spring = { depth: 6, velocity: 0 };
  let frame = 0,
    last = 0,
    load = 6,
    pressed = false,
    reduced = false;
  const draw = () => {
    const d = spring.depth;
    foot?.style.setProperty('--depth', String(d / 72));
    sheet?.style.setProperty('--depth', String(d / 72));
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
    bindCanopy(element: HTMLElement | null) {
      canopy = element;
      canopy?.style.setProperty('--gust', String(gust));
    },
    bindPeg(element: HTMLElement | null) {
      peg = element;
    },
    pegBounds() {
      return peg?.getBoundingClientRect();
    },
    bindSheet(element: HTMLElement | null) {
      sheet = element;
      sheet?.style.setProperty('--opening', String(opening));
      pressed = false;
      draw();
      schedule();
    },
    bindFoot(element: HTMLElement | null) {
      foot = element;
      cancelAnimationFrame(frame);
      frame = 0;
      if (element) {
        element.style.setProperty('--gust', String(gust));
        draw();
        schedule();
      }
    },
    load(force: number, lift: number, wind = 0) {
      if (gust !== wind) {
        gust = wind;
        canopy?.style.setProperty('--gust', String(wind));
        foot?.style.setProperty('--gust', String(wind));
      }
      if (opening !== lift) {
        opening = lift;
        sheet?.style.setProperty('--opening', String(lift));
      }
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
