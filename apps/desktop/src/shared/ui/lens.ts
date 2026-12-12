/** Optical edge of a rounded lens. Only the light field of the control is
 * sampled. Text and icons remain sharp DOM content. */
export function lensNormal(x: number, y: number, w: number, h: number) {
  const radius = Math.min(w, h) / 2;
  const dx = x - Math.min(w - radius, Math.max(radius, x));
  const dy = y - Math.min(h - radius, Math.max(radius, y));
  const distance = Math.hypot(dx, dy);
  const edge = radius - distance;
  if (edge < 0 || edge >= radius * 0.48) return null;
  // A short elliptical bevel with a flat, readable centre.
  const sin = 1 - edge / (radius * 0.48);
  const cos = Math.sqrt(1 - sin * sin);
  const refracted = Math.asin(sin / 1.46);
  const offset = Math.tan(Math.asin(sin) - refracted) * (radius * 0.44 + edge);
  return { x: dx / distance, y: dy / distance, depth: sin, offset, cos };
}

export function paintLens(canvas: HTMLCanvasElement, width: number, height: number) {
  const ctx = canvas.getContext('2d');
  if (!ctx || !width || !height) return;
  const pixels = Math.min(devicePixelRatio, 2);
  const w = Math.round(width * pixels),
    h = Math.round(height * pixels);
  if (canvas.width === w && canvas.height === h) return;
  canvas.width = w;
  canvas.height = h;
  const field = ctx.createImageData(w, h);
  // Bake the normal-dependent rim only on size changes. The moving light
  // and colour under it are composited separately by the WebView.
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const n = lensNormal(x + 0.5, y + 0.5, w, h);
      if (!n) continue;
      const facing = -(n.x * 0.48 + n.y * 0.88);
      const glint = Math.pow(Math.max(0, 2 * n.depth * n.cos * facing), 6);
      const returnLight = Math.pow(Math.max(0, -facing), 4) * n.depth ** 3;
      const sample = (y + 0.5 - n.y * n.offset) / h;
      const band = Math.max(0, 1 - Math.abs(sample - 0.28) * 3);
      const light = Math.min(1, glint + 0.66 * returnLight + 0.44 * band);
      const i = (y * w + x) * 4;
      field.data[i] = 97 + 158 * light;
      field.data[i + 1] = 127 + 128 * light;
      field.data[i + 2] = 224 + 31 * light;
      field.data[i + 3] = 255 * Math.min(0.92, n.depth ** 2 * (0.17 + light * 0.55) + glint * 0.32);
    }
  ctx.putImageData(field, 0, 0);
}

/** Stretch as the pointer leaves a detent and settle over the next choice. */
export function lensPosition(x: number, width: number, centre: number, track: number) {
  const travel = Math.max(0, Math.min(track - width, centre - width / 2));
  const strain = Math.min(1, Math.abs(centre - (x + width / 2)) / Math.max(1, width));
  return { left: travel, scaleX: 1 + 0.1 * strain, scaleY: 1 - 0.08 * strain };
}
