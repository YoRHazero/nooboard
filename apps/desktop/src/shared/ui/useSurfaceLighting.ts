import { useEffect } from 'react';

const reactive = [
  '.button',
  '.icon-button',
  '.clipboard-targets',
  '.select-control',
  '.recent-receipt',
  '.toggle',
  '.target-picker label',
  '.choice-rail > button',
].join(',');

/** Light follows the point of contact. One frame at most, on the active
 * control only. The native text selection and keyboard paths are untouched. */
export function useSurfaceLighting(enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    let pending = 0;
    let control: HTMLElement | null = null;
    let x = 0,
      y = 0;
    const paint = () => {
      pending = 0;
      if (!control?.isConnected) return;
      const r = control.getBoundingClientRect();
      if (!r.width || !r.height) return;
      const u = Math.min(1, Math.max(0, (x - r.left) / r.width));
      const v = Math.min(1, Math.max(0, (y - r.top) / r.height));
      control.style.setProperty('--touch-x', u * 100 + '%');
      control.style.setProperty('--touch-y', v * 100 + '%');
      if (control.matches('.choice-rail button')) {
        control.parentElement?.style.setProperty('--shine', u * 100 + '%');
      }
      control.style.setProperty('--pitch', (0.5 - v) * 4 + 'deg');
      control.style.setProperty('--turn', (u - 0.5) * Math.min(6, 390 / r.width) + 'deg');
    };
    const point = (event: PointerEvent) => {
      if (event.pointerType === 'touch' || !(event.target instanceof Element)) return;
      control = event.target.closest<HTMLElement>(reactive);
      if (!control || control.matches(':disabled')) return;
      x = event.clientX;
      y = event.clientY;
      pending ||= requestAnimationFrame(paint);
    };
    document.addEventListener('pointermove', point, { passive: true });
    return () => {
      cancelAnimationFrame(pending);
      document.removeEventListener('pointermove', point);
    };
  }, [enabled]);
}
