/** Sample the rounded bevel in lens-local CSS pixels. */
export function lensNormal(x: number, y: number, w: number, h: number) {
  const radius = Math.min(w, h) / 2;
  const dx = x - Math.min(w - radius, Math.max(radius, x));
  const dy = y - Math.min(h - radius, Math.max(radius, y));
  const distance = Math.hypot(dx, dy);
  const edge = radius - distance;
  if (edge < 0 || edge >= radius * 0.48) return null;
  // A short elliptical bevel with a flat, readable centre.
  const sin = 1 - edge / (radius * 0.48);
  const refracted = Math.asin(sin / 1.46);
  const offset = Math.tan(Math.asin(sin) - refracted) * (radius * 0.44 + edge);
  return { x: dx / distance, y: dy / distance, depth: sin, offset };
}

// R and G displace the underlying pixels along x and y. Mid-grey is neutral.
// Taper the last pixel so dragging past a glyph never severs its outline.
export const displacementScale = 12;
export function displacement(x: number, y: number, w: number, h: number) {
  const n = lensNormal(x, y, w, h);
  if (!n) return [128, 128];
  const taper = Math.min(1, (1 - n.depth) * 6);
  const strength = (Math.min(5, n.offset * 0.55) * taper * 255) / displacementScale;
  return [Math.round(128 - strength * n.x), Math.round(128 - strength * n.y)];
}

export function lensMap(w: number, h: number) {
  const canvas = document.createElement('canvas');
  canvas.width = w * 2;
  canvas.height = h * 2;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  const map = ctx.createImageData(canvas.width, canvas.height);
  for (let y = 0; y < canvas.height; y++) {
    for (let x = 0; x < canvas.width; x++) {
      const [r, g] = displacement((x + 0.5) / 2, (y + 0.5) / 2, w, h);
      const i = 4 * (y * canvas.width + x);
      map.data[i] = r;
      map.data[i + 1] = g;
      map.data[i + 3] = 255;
    }
  }
  ctx.putImageData(map, 0, 0);
  return canvas.toDataURL();
}
/** Stretch as the pointer leaves a detent and settle over the next choice. */
export function lensPosition(x: number, width: number, centre: number, track: number) {
  const travel = Math.max(0, Math.min(track - width, centre - width / 2));
  const strain = Math.min(1, Math.abs(centre - (x + width / 2)) / Math.max(1, width));
  return { left: travel, scaleX: 1 + 0.1 * strain, scaleY: 1 - 0.08 * strain };
}
