import type { LngLat } from '@jafari/maps';
import { datasets } from '../../lib/data';
import type { Feature } from '../../lib/geofiles';
import { ensureData, layers } from '../places/layers';
import { places } from '../places/store';
import { inside } from './answers';
import type { Spots } from './mine-check';
import { own } from './own-store';
import { nameOf } from './own-table';

/** A place of the user: a row of the open table, a saved place or an object of an own layer. */
export interface Mine {
  name: string;
  at: LngLat;
  /** Its place in the table. */
  row?: number;
  rough: boolean;
}
export interface Objects extends Spots {
  from: 'file' | 'saved';
  list: Mine[];
  /** Rows without a place, and layers that were too much to look through. */
  off: number;
  heavy: number;
}
/** Objects of all layers together. */
const MOST = 20_000;
/** Between two points of a line or an area, degrees: a long border is not only its corners. */
const STEP = 0.1;
const EACH = 200;

/** Points that stand for an object: enough of them to measure from. */
export function pointsOf(g: Feature['geometry']): LngLat[] {
  if (g.type === 'Point') return [g.coordinates];
  const lines = g.type === 'LineString' ? [g.coordinates] : g.coordinates;
  const all = lines.flatMap((l) =>
    l.flatMap((p, i): LngLat[] => {
      const q = l[i + 1];
      const n = q ? Math.min(100, Math.ceil(Math.max(Math.abs(q[0] - p[0]), Math.abs(q[1] - p[1])) / STEP)) : 1;
      return Array.from({ length: Math.max(1, n) }, (_, k) => (q ? [p[0] + ((q[0] - p[0]) * k) / Math.max(1, n), p[1] + ((q[1] - p[1]) * k) / Math.max(1, n)] : p));
    }),
  );
  if (g.type === 'Polygon') {
    const ring = g.coordinates[0]!;
    const [xs, ys] = [ring.map((p) => p[0]), ring.map((p) => p[1])];
    const [w, s, e, n] = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
    // Points inside as well: what burns in the middle of a large field is far from its border.
    const side = Math.max(STEP, (e - w) / 30, (n - s) / 30);
    const within: LngLat[] = [];
    for (let x = w + side / 2; x < e; x += side) for (let y = s + side / 2; y < n; y += side) if (inside([x, y], [g.coordinates])) within.push([x, y]);
    return [[(w + e) / 2, (s + n) / 2], ...thin(all), ...within];
  }
  return thin(all);
}

function thin(all: readonly LngLat[]): LngLat[] {
  const step = Math.ceil(all.length / EACH);
  return all.filter((_, i) => i % step === 0);
}

const until = async (done: () => boolean, ms: number) => {
  for (let i = 0; i < ms / 100 && !done(); i++) await new Promise((r) => setTimeout(r, 100));
};
interface One {
  mine: Mine;
  points: LngLat[];
  rings?: LngLat[][];
}
/** A watch keeps a copy of the places in a layer of its own: one place is not two. */
export function once(rows: readonly One[]): One[] {
  const had = new Set<string>();
  return rows.filter((r) => {
    if (r.points.length !== 1) return true;
    const key = `${r.mine.at.map((x) => x.toFixed(6)).join()} ${r.mine.name}`;
    return !had.has(key) && !!had.add(key);
  });
}
const make = (from: Objects['from'], rows: One[], off = 0, heavy = 0): Objects => ({ from, off, heavy, list: rows.map((r) => r.mine), points: rows.flatMap((r) => r.points), of: rows.flatMap((r, i) => r.points.map(() => i)), areas: rows.flatMap((r, object) => (r.rings ? [{ object, rings: r.rings }] : [])) });

/** Without the network and at once: is there anything of the user at all. */
export const hasSaved = () => !!places.get().items?.length || !!layers.get().items?.length;

/** `rows`: only these of the table. */
export function ofTable(rows?: readonly number[]): Objects | null {
  const { table, spots } = own.get();
  if (!table) return null;
  const all = rows ?? table.cells.map((_, i) => i);
  return make('file', all.flatMap((row) => (spots[row] ? [{ mine: { name: nameOf(table, row), at: spots[row].at, row, rough: spots[row].sure === 'rough' }, points: [spots[row].at] }] : [])), all.filter((i) => !spots[i]).length);
}

/** Saved places and own layers; `only`: layers with these ids, or just the places. */
export async function saved(of: 'any' | 'places' | 'layers' = 'any', only?: readonly string[]): Promise<Objects> {
  // The page may have been opened a moment ago.
  await until(() => (places.get().items !== null || !!places.get().error) && (layers.get().items !== null || !!layers.get().error), 4000);
  const rows: One[] = [];
  if (of !== 'layers') for (const p of places.get().items ?? []) rows.push({ mine: { name: p.name, at: p.position, rough: false }, points: [p.position] });
  let heavy = 0;
  if (of !== 'places')
    for (const l of layers.get().items ?? []) {
      if (only && !only.includes(l.id)) continue;
      const full = rows.length + l.count > MOST ? null : await ensureData(l.id).catch(() => null);
      if (!full) {
        heavy++;
        continue;
      }
      full.data.features.forEach((f, i) => {
        const points = pointsOf(f.geometry);
        if (points.length) rows.push({ mine: { name: f.properties.name || `${l.name}, ${i + 1}`, at: points[0]!, rough: false }, points, ...(f.geometry.type === 'Polygon' && { rings: f.geometry.coordinates }) });
      });
    }
  return make('saved', once(rows), 0, heavy);
}
export const dataset = () => datasets.get().current?.id ?? '';
