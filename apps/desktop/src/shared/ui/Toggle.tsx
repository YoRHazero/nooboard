import { useRef, type PointerEvent } from 'react';

interface Drag {
  id: number;
  origin: number;
  moved: boolean;
}
export function Toggle({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  const drag = useRef<Drag | null>(null);
  const suppressClick = useRef(false);
  function reset(button: HTMLButtonElement) {
    drag.current = null;
    button.style.removeProperty('--travel');
    delete button.dataset.dragging;
  }
  function position(event: PointerEvent<HTMLButtonElement>) {
    const { left, width } = event.currentTarget.getBoundingClientRect();
    // The thumb centres are half a track width apart.
    return Math.max(0, Math.min(1, ((event.clientX - left) / width) * 2 - 0.5));
  }
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      disabled={disabled}
      className="toggle"
      onPointerDown={(e) => {
        if (e.button !== 0 || !e.isPrimary) return;
        suppressClick.current = false;
        drag.current = { id: e.pointerId, origin: e.clientX, moved: false };
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d || d.id !== e.pointerId) return;
        if (!d.moved && Math.abs(e.clientX - d.origin) < 4) return;
        d.moved = true;
        e.currentTarget.dataset.dragging = 'true';
        e.currentTarget.style.setProperty('--travel', String(position(e)));
      }}
      onPointerUp={(e) => {
        const d = drag.current;
        if (!d || d.id !== e.pointerId) return;
        const { left, right, top, bottom } = e.currentTarget.getBoundingClientRect();
        const outside =
          e.clientY < top - 10 ||
          e.clientY > bottom + 10 ||
          (!d.moved && (e.clientX < left || e.clientX > right));
        suppressClick.current = d.moved || outside;
        reset(e.currentTarget);
        const next = position(e) >= 0.5;
        if (d.moved && !disabled && !outside && next !== checked) onChange(next);
      }}
      onLostPointerCapture={(e) => {
        if (drag.current?.id === e.pointerId) reset(e.currentTarget);
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && drag.current) {
          e.preventDefault();
          suppressClick.current = true;
          reset(e.currentTarget);
        }
      }}
      onClick={(e) => {
        if (!suppressClick.current || e.detail === 0) onChange(!checked);
        suppressClick.current = false;
      }}
    >
      <span />
    </button>
  );
}
