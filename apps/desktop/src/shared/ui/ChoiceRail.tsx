import { useLayoutEffect, useRef, type PointerEvent, type ReactNode } from 'react';

import { lensPosition } from './lens';
import { NavLens } from './NavLens';

const active = 'button:is([aria-pressed="true"],[aria-current="page"])';

function place(row: HTMLDivElement, button: HTMLButtonElement | null) {
  const mark = row.firstElementChild as HTMLElement;
  mark.hidden = !button;
  if (!button) return;
  mark.style.width = button.offsetWidth + 'px';
  mark.style.height = button.offsetHeight + 'px';
  mark.style.transform = `translate(${button.offsetLeft}px,${button.offsetTop}px)`;
}

/** Buttons keep their native click and keyboard behaviour. A drag previews
 * one choice at a time. Only a release on the rail can commit that choice. */
export function ChoiceRail({
  children,
  label,
  glass = false,
  className = 'segmented',
}: {
  children: ReactNode;
  label?: string;
  glass?: boolean;
  className?: string;
}) {
  const rail = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; x: number; cancelled: boolean; origin: number } | null>(null);
  const suppress = useRef(false);
  useLayoutEffect(() => {
    const row = rail.current!;
    const sync = () =>
      place(row, row.querySelector('[data-candidate]') ?? row.querySelector(active));
    sync();
    const observer = new ResizeObserver(sync);
    for (const button of row.querySelectorAll('button')) observer.observe(button);
    observer.observe(row);
    return () => observer.disconnect();
  }, [children]);

  const preview = (row: HTMLDivElement, button: HTMLButtonElement | null) => {
    const previous = row.querySelector('[data-candidate]');
    if (previous === button && button) return;
    previous?.removeAttribute('data-candidate');
    if (button) button.dataset.candidate = '';
    place(row, button ?? row.querySelector(active));
  };
  function start(e: PointerEvent<HTMLDivElement>) {
    if (
      !e.isPrimary ||
      e.button !== 0 ||
      !(e.target instanceof Element) ||
      !e.target.closest('button:enabled')
    )
      return;
    suppress.current = false;
    const button = e.target.closest<HTMLButtonElement>('button')!;
    drag.current = {
      id: e.pointerId,
      x: e.clientX,
      cancelled: false,
      origin: button.offsetLeft + button.offsetWidth / 2,
    };
  }
  function move(e: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (!d || d.id !== e.pointerId || d.cancelled || !e.buttons) return;
    const row = e.currentTarget;
    if (!row.hasPointerCapture(d.id)) {
      if (Math.abs(e.clientX - d.x) < 5) return;
      row.setPointerCapture(d.id);
      suppress.current = true;
    }
    const button = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest<HTMLButtonElement>('button:enabled');
    const candidate = button && row.contains(button) ? button : null;
    preview(row, candidate);
    if (!candidate) return;

    const lens = row.firstElementChild as HTMLElement;
    const position = lensPosition(
      candidate.offsetLeft,
      candidate.offsetWidth,
      d.origin + e.clientX - d.x,
      row.clientWidth,
    );
    lens.style.transform = `translate(${position.left}px,${candidate.offsetTop}px) scale(${position.scaleX},${position.scaleY})`;
  }
  function end(e: PointerEvent<HTMLDivElement>) {
    const row = e.currentTarget;
    if (e.type === 'lostpointercapture' && e.target !== row) return;
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    drag.current = null;
    const candidate = row.querySelector<HTMLButtonElement>('[data-candidate]');
    preview(row, null);
    if (
      e.type === 'pointerup' &&
      !d.cancelled &&
      candidate?.contains(document.elementFromPoint(e.clientX, e.clientY))
    ) {
      candidate.focus({ preventScroll: true });
      candidate.click();
    }
  }
  return (
    <div
      className={`choice-rail ${className}`}
      ref={rail}
      role={label ? 'group' : undefined}
      aria-label={label}
      onPointerDown={start}
      onPointerMove={(e) => {
        if (glass) {
          const bounds = e.currentTarget.getBoundingClientRect();
          e.currentTarget.style.setProperty(
            '--shine',
            ((e.clientX - bounds.left) / bounds.width) * 100 + '%',
          );
        }
        move(e);
      }}
      onPointerUp={end}
      onLostPointerCapture={end}
      onPointerCancel={end}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && drag.current) {
          e.preventDefault();
          drag.current.cancelled = true;
          suppress.current = true;
          preview(e.currentTarget, null);
        }
      }}
      onClickCapture={(e) => {
        if (suppress.current && e.detail !== 0) {
          e.preventDefault();
          e.stopPropagation();
          suppress.current = false;
        }
      }}
    >
      <span className="choice-mark" aria-hidden="true" />
      {glass ? <NavLens>{children}</NavLens> : children}
    </div>
  );
}
