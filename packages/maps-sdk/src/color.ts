/** `#rgb`, `#rrggbb` or `#rrggbbaa` to 0..1 components. */
export function parseColor(text: string, opacity = 1): Float32Array {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(text);
  if (!m) throw new TypeError(`Not a colour: ${text}`);
  let h = m[1]!;
  if (h.length === 3) h = [...h].map((c) => c + c).join('');
  const v = [0, 2, 4, 6].map((i) => (i < h.length ? parseInt(h.slice(i, i + 2), 16) / 255 : 1));
  v[3]! *= Math.min(Math.max(opacity, 0), 1);
  return Float32Array.from(v);
}
