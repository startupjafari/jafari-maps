import { parseColor } from './color.js';
import type { LngLat, Padding } from './types.js';

export function amount(name: string, n: number, most: number): number {
  if (!(n <= most)) throw new TypeError(`${name}: ${n} are more than ${most}`);
  return n;
}

export function within(name: string, v: number, low: number, high: number): number {
  if (!(typeof v === 'number' && v >= low && v <= high)) throw new TypeError(`${name} is not a number from ${low} to ${high}`);
  return v;
}

/** One number for every part; `usual` where there is no list. */
export function numbers(name: string, v: readonly number[] | undefined, n: number, usual: number, low: number, high: number): Float32Array {
  if (!v) return new Float32Array(n).fill(usual);
  if (v.length !== n) throw new TypeError(`${name} has ${v.length} entries for ${n}`);
  return Float32Array.from(v, (x) => within(`An entry of ${name}`, x, low, high));
}

/** Four bytes for every part. Thousands of parts have few colours. */
export function paint(name: string, v: readonly string[] | undefined, n: number, usual: string, opacity?: number): Uint8Array {
  if (v && v.length !== n) throw new TypeError(`${name} has ${v.length} entries for ${n}`);
  const known = new Map<string, Uint8Array>();
  const of = (text: string) => {
    let c = known.get(text);
    if (!c) known.set(text, (c = Uint8Array.from(parseColor(text, opacity), (x) => Math.round(x * 255))));
    return c;
  };
  // A wrong common colour is an error even if it is not used.
  const common = of(usual);
  const out = new Uint8Array(n * 4);
  for (let i = 0; i < n; i++) out.set(v ? of(v[i]!) : common, i * 4);
  return out;
}

export function place(out: Float64Array, at: number, p: LngLat): void {
  const [lng, lat] = p;
  if (!Number.isFinite(lng) || !Number.isFinite(lat) || Math.abs(lng) > 540 || Math.abs(lat) > 90) throw new TypeError('An overlay coordinate is not a longitude and a latitude');
  out[at] = lng;
  out[at + 1] = lat;
}

export function edge(o: { outline?: { color: string; width: number }; opacity?: number }): { outlineColor: Float32Array; outline: number } {
  if (!o.outline) return { outlineColor: new Float32Array(), outline: 0 };
  return { outlineColor: parseColor(o.outline.color, o.opacity), outline: within('outline.width', o.outline.width, 0, 64) };
}

export function rank(v = 0): number {
  return Math.round(within('order', v, -1e9, 1e9));
}

export function finite(...values: number[]): void {
  if (!values.every(Number.isFinite)) throw new TypeError('A coordinate or camera value is not a finite number');
}

export function full(p: number | Padding | undefined): Required<Padding> {
  if (typeof p === 'number') return { top: p, right: p, bottom: p, left: p };
  return { top: p?.top ?? 0, right: p?.right ?? 0, bottom: p?.bottom ?? 0, left: p?.left ?? 0 };
}
