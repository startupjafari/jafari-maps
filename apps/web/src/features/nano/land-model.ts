import type { LngLat } from '@jafari/maps';

/* A project of a building: a prism over its footprint, or the triangles of a GLB file (glTF 2.0, Khronos). Only shapes and plain colours are read. */

/** Triangles in metres: to the east, to the north, up; three corners after one another. */
export interface Model {
  name: string;
  positions: Float32Array;
  /** `#rrggbb` of every triangle. */
  colors: string[];
  /** Metres: to the east, to the north, up. */
  size: [number, number, number];
}
export const LIMIT = { bytes: 20 * 1024 * 1024, triangles: 200_000 };
export class ModelProblem extends Error {}

type Matrix = readonly number[];
const ONE: Matrix = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
const times = (a: Matrix, b: Matrix): Matrix => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((s, k) => s + a[k * 4 + (i % 4)]! * b[Math.floor(i / 4) * 4 + k]!, 0));
function matrixOf(n: Record<string, unknown>): Matrix {
  if (Array.isArray(n.matrix) && n.matrix.length === 16) return n.matrix as number[];
  const [tx, ty, tz] = (n.translation as number[]) ?? [0, 0, 0];
  const [x, y, z, w] = (n.rotation as number[]) ?? [0, 0, 0, 1];
  const [sx, sy, sz] = (n.scale as number[]) ?? [1, 1, 1];
  return [
    (1 - 2 * (y! * y! + z! * z!)) * sx!, 2 * (x! * y! + z! * w!) * sx!, 2 * (x! * z! - y! * w!) * sx!, 0,
    2 * (x! * y! - z! * w!) * sy!, (1 - 2 * (x! * x! + z! * z!)) * sy!, 2 * (y! * z! + x! * w!) * sy!, 0,
    2 * (x! * z! + y! * w!) * sz!, 2 * (y! * z! - x! * w!) * sz!, (1 - 2 * (x! * x! + y! * y!)) * sz!, 0,
    tx!, ty!, tz!, 1,
  ];
}
const PARTS: Record<string, number> = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4 };
interface Json {
  scene?: number;
  scenes?: { nodes?: number[] }[];
  nodes?: Record<string, unknown>[];
  meshes?: { primitives: { attributes: Record<string, number>; indices?: number; material?: number; mode?: number }[] }[];
  materials?: { pbrMetallicRoughness?: { baseColorFactor?: number[] } }[];
  accessors?: { bufferView?: number; byteOffset?: number; componentType: number; count: number; type: string; sparse?: unknown }[];
  bufferViews?: { buffer: number; byteOffset?: number; byteLength: number; byteStride?: number }[];
  extensionsRequired?: string[];
}

/** Everything of the file is checked before it is used: it comes from anywhere. */
export function readGlb(name: string, bytes: ArrayBuffer): Model {
  const bad = (): never => {
    throw new ModelProblem('not a model of plain triangles');
  };
  if (bytes.byteLength > LIMIT.bytes || bytes.byteLength < 20) bad();
  const view = new DataView(bytes);
  if (view.getUint32(0, true) !== 0x46546c67 || view.getUint32(4, true) !== 2) bad();
  let json: Json | null = null;
  let bin: DataView | null = null;
  for (let at = 12; at + 8 <= bytes.byteLength; ) {
    const [length, kind] = [view.getUint32(at, true), view.getUint32(at + 4, true)];
    if (at + 8 + length > bytes.byteLength) bad();
    if (kind === 0x4e4f534a && !json) {
      try {
        json = JSON.parse(new TextDecoder().decode(new Uint8Array(bytes, at + 8, length))) as Json;
      } catch {
        bad();
      }
    } else if (kind === 0x004e4942 && !bin) bin = new DataView(bytes, at + 8, length);
    at += 8 + length + ((4 - (length % 4)) % 4);
  }
  if (!json || !bin || json.extensionsRequired?.length) return bad();
  const [doc, data] = [json, bin];
  const read = (n: number, parts: number): (i: number, k: number) => number => {
    const a = doc.accessors?.[n];
    const v = a?.bufferView === undefined ? undefined : doc.bufferViews?.[a.bufferView];
    if (!a || !v || a.sparse || v.buffer !== 0 || PARTS[a.type] !== parts) return bad();
    const wide = { 5126: 4, 5125: 4, 5123: 2, 5121: 1 }[a.componentType] ?? bad();
    const stride = v.byteStride ?? wide * parts;
    const from = (v.byteOffset ?? 0) + (a.byteOffset ?? 0);
    if (!(a.count > 0) || !(from >= 0) || from + stride * (a.count - 1) + wide * parts > data.byteLength) bad();
    return (i, k) => {
      if (!(i < a.count)) bad();
      const at = from + stride * i + wide * k;
      return a.componentType === 5126 ? data.getFloat32(at, true) : wide === 4 ? data.getUint32(at, true) : wide === 2 ? data.getUint16(at, true) : data.getUint8(at);
    };
  };
  const out: number[] = [];
  const colors: string[] = [];
  let seen = 0;
  const walk = (n: number, m: Matrix, depth: number) => {
    const node = doc.nodes?.[n];
    // A node that is its own child would never end.
    if (!node || depth > 32 || ++seen > 20_000) return void bad();
    const at = times(m, matrixOf(node));
    const mesh = typeof node.mesh === 'number' ? doc.meshes?.[node.mesh] : undefined;
    for (const p of mesh?.primitives ?? []) {
      if ((p.mode ?? 4) !== 4) continue;
      const position = read(p.attributes.POSITION ?? -1, 3);
      const index = p.indices === undefined ? null : read(p.indices, 1);
      const count = (p.indices === undefined ? doc.accessors![p.attributes.POSITION!] : doc.accessors![p.indices])!.count;
      if (colors.length + count / 3 > LIMIT.triangles) bad();
      const base = p.material === undefined ? undefined : doc.materials?.[p.material]?.pbrMetallicRoughness?.baseColorFactor;
      // The file has light as it is, the screen has it as it is seen.
      const color = `#${[0, 1, 2].map((k) => Math.round(255 * Math.min(1, Math.max(0, base?.[k] ?? 0.8)) ** (1 / 2.2)).toString(16).padStart(2, '0')).join('')}`;
      for (let i = 0; i + 2 < count; i += 3) {
        for (let k = 0; k < 3; k++) {
          const v = index ? index(i + k, 0) : i + k;
          const [x, y, z] = [position(v, 0), position(v, 1), position(v, 2)];
          const [a, b, c] = [0, 1, 2].map((r) => at[r]! * x + at[4 + r]! * y + at[8 + r]! * z + at[12 + r]!) as [number, number, number];
          if (![a, b, c].every((q) => Math.abs(q) < 1e7)) bad();
          // Up is Y there and its front looks to +Z: to the south.
          out.push(a, -c, b);
        }
        colors.push(color);
      }
    }
    for (const c of (node.children as number[] | undefined) ?? []) walk(c, at, depth + 1);
  };
  const roots = doc.scenes?.[doc.scene ?? 0]?.nodes ?? doc.nodes?.map((_, i) => i) ?? [];
  roots.forEach((n) => walk(n, ONE, 0));
  if (!colors.length) bad();
  // It stands on the ground with its middle over the place.
  const low = [Infinity, Infinity, Infinity];
  const high = [-Infinity, -Infinity, -Infinity];
  out.forEach((v, i) => ([low[i % 3], high[i % 3]] = [Math.min(low[i % 3]!, v), Math.max(high[i % 3]!, v)]));
  const shift = [(low[0]! + high[0]!) / 2, (low[1]! + high[1]!) / 2, low[2]!];
  return { name: name.replace(/\.glb$/i, '').slice(0, 80), positions: Float32Array.from(out, (v, i) => v - shift[i % 3]!), colors, size: [high[0]! - low[0]!, high[1]! - low[1]!, high[2]! - low[2]!] };
}

const DEGREE = 111_195.08;
/** Where the corners of a model are on the map. */
export function placed(m: Model, at: LngLat, turn: number, scale: number): { coordinates: LngLat[]; heights: number[] } {
  const [sin, cos] = [Math.sin((turn * Math.PI) / 180), Math.cos((turn * Math.PI) / 180)];
  const wide = DEGREE * Math.cos((at[1] * Math.PI) / 180);
  const coordinates: LngLat[] = [];
  const heights: number[] = [];
  for (let i = 0; i < m.positions.length; i += 3) {
    const [x, y, z] = [m.positions[i]! * scale, m.positions[i + 1]! * scale, m.positions[i + 2]! * scale];
    coordinates.push([at[0] + (x * cos + y * sin) / wide, at[1] + (y * cos - x * sin) / DEGREE]);
    heights.push(z);
  }
  return { coordinates, heights };
}

/** Triangles of a ring that does not cross itself, as numbers of its corners: ears are cut one by one. */
export function earsOf(ring: readonly LngLat[]): [number, number, number][] {
  const cross = (a: LngLat, b: LngLat, c: LngLat) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
  const area = ring.reduce((s, p, i) => s + p[0] * ring[(i + 1) % ring.length]![1] - ring[(i + 1) % ring.length]![0] * p[1], 0);
  const left = ring.map((_, i) => i);
  // Against the clock, as a face is seen from above.
  if (area < 0) left.reverse();
  const out: [number, number, number][] = [];
  while (left.length > 2) {
    const n = left.length;
    let k = left.findIndex((v, i) => {
      const [a, b, c] = [left[(i + n - 1) % n]!, v, left[(i + 1) % n]!];
      return cross(ring[a]!, ring[b]!, ring[c]!) > 0 && !left.some((o) => o !== a && o !== b && o !== c && cross(ring[a]!, ring[b]!, ring[o]!) >= 0 && cross(ring[b]!, ring[c]!, ring[o]!) >= 0 && cross(ring[c]!, ring[a]!, ring[o]!) >= 0);
    });
    // Corners in one line leave no ear.
    if (k < 0) k = 0;
    out.push([left[(k + n - 1) % n]!, left[k]!, left[(k + 1) % n]!]);
    left.splice(k, 1);
  }
  return out;
}

/** The walls and the flat roof over a footprint. */
export function prism(ring: readonly LngLat[], height: number): { coordinates: LngLat[]; heights: number[] } {
  const coordinates: LngLat[] = [];
  const heights: number[] = [];
  const face = (...all: [LngLat, number][]) => all.forEach(([p, h]) => (coordinates.push(p), heights.push(h)));
  const roof = earsOf(ring);
  roof.forEach((t) => face(...t.map((i): [LngLat, number] => [ring[i]!, height])));
  const area = ring.reduce((s, p, i) => s + p[0] * ring[(i + 1) % ring.length]![1] - ring[(i + 1) % ring.length]![0] * p[1], 0);
  const round = area < 0 ? ring.toReversed() : ring;
  round.forEach((a, i) => {
    const b = round[(i + 1) % round.length]!;
    face([a, 0], [b, 0], [b, height]);
    face([a, 0], [b, height], [a, height]);
  });
  return { coordinates, heights };
}

/* The project outlives the page, in this browser only. The file is not kept with it: it would not fit. */
const KEY = 'jm.nano.house';
export interface Kept {
  points: LngLat[];
  height: number;
}
export function keep(p: Kept | null) {
  try {
    if (p) localStorage.setItem(KEY, JSON.stringify(p));
    else localStorage.removeItem(KEY);
  } catch {
    // A full or closed storage: the project lives as long as the page.
  }
}
export function kept(): Kept | null {
  try {
    const p = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Kept | null;
    const good = !!p && Number.isFinite(p.height) && Array.isArray(p.points) && p.points.length > 2 && p.points.length < 1000 && p.points.every((c) => Array.isArray(c) && c.length === 2 && c.every(Number.isFinite));
    return good ? { points: p.points, height: Math.min(1000, Math.max(1, p.height)) } : null;
  } catch {
    return null;
  }
}
