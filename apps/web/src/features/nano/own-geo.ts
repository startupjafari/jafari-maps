import type { LngLat } from '@jafari/maps';
import type { Geometry } from '../../lib/geofiles';
import { type Book, type Cell, decode, LIMITS, no, one, type Raw, scan, unpacker, type Zip } from './own-read';
import { middleOf } from './own-shape';
import { type Turned, turnerOf } from './own-projection';
import { Database } from './own-sqlite';

/* Files of other map programs: KML and KMZ, Shapefile, GeoPackage. Everything is read here, in the browser. */

interface Thing {
  shape: Geometry;
  cells: Cell[];
}
/** Points of all shapes together: more would only make the page stand still. */
const POINTS = 1_000_000;

/** Rows of things: a line or an area stands at its middle and keeps its form. */
function rowsOf(head: string[], things: readonly Thing[], skipped: number, note?: Raw['note']): Raw {
  if (!things.length) no('nopoints');
  if (things.length > LIMITS.rows) no('rows');
  const names = head.length ? head : ['№'];
  const list = things.flatMap((t, i) => {
    const at = middleOf(t.shape);
    return at ? [{ at, shape: t.shape.type === 'Point' ? null : t.shape, cells: head.length ? t.cells : [i + 1] }] : [];
  });
  return {
    rows: [names, ...list.map((x) => x.cells)], at: [null, ...list.map((x) => x.at)], comma: 'decimal', skipped: skipped + things.length - list.length,
    ...(list.some((x) => x.shape) && { shapes: [null, ...list.map((x) => x.shape)] }), ...(note && { note }),
  };
}
const cellOf = (s: string): Cell => {
  const v = s.trim();
  // A number that is written just as a number is written; "007" and "+7…" are words.
  return !v ? null : /^-?(?:0|[1-9]\d{0,14})(?:\.\d+)?$/.test(v) ? Number(v) : v.slice(0, 2000);
};

/* ---- KML ---- */

export const readKml = async (text: string): Promise<Book> => one(kmlRaw(text));
function kmlRaw(text: string): Raw {
  const keys = new Map<string, number>([['name', 0]]);
  const things: Thing[] = [];
  let skipped = 0;
  let points = 0;
  let isKml = false;
  let mark: { cells: Cell[]; shapes: Geometry[] } | null = null;
  let [words, taking]: [string, 'name' | 'value' | 'coordinates' | null] = ['', null];
  let key = '';
  let rings: LngLat[][] = [];
  const inside: string[] = [];
  const has = (name: string) => inside.includes(name);
  const put = (k: string, v: Cell) => {
    if (!keys.has(k)) {
      if (keys.size >= LIMITS.columns) no('wide');
      keys.set(k, keys.size);
    }
    const i = keys.get(k)!;
    while (mark!.cells.length <= i) mark!.cells.push(null);
    mark!.cells[i] = v;
  };
  const line = (s: string): LngLat[] =>
    s.trim().split(/\s+/).flatMap((t): LngLat[] => {
      const [x, y] = t.split(',').map(Number);
      if (++points > POINTS) no('rows');
      return Number.isFinite(x) && Number.isFinite(y) && Math.abs(x!) <= 180 && Math.abs(y!) <= 90 ? [[x!, y!]] : [];
    });
  scan(text, {
    open(name, attr) {
      inside.push(name);
      if (inside.length > 200) no('broken');
      if (name === 'kml') isKml = true;
      if (name === 'Placemark') mark = { cells: [], shapes: [] };
      if (!mark) return;
      words = '';
      if (name === 'Polygon') rings = [];
      if (name === 'Data' || name === 'SimpleData') key = attr('name') ?? '';
      taking = name === 'name' && inside.at(-2) === 'Placemark' ? 'name' : name === 'value' || name === 'SimpleData' ? 'value' : name === 'coordinates' ? 'coordinates' : null;
    },
    text: (s) => void (taking && (words += s)),
    close(name) {
      if (inside.pop() !== name) no('broken');
      if (!mark) return;
      if (taking === 'name') put('name', words.trim() || null);
      else if (taking === 'value' && key) put(key, cellOf(words));
      else if (taking === 'coordinates') {
        const l = line(words);
        if (has('Polygon')) {
          if (l.length > 3) has('outerBoundaryIs') ? rings.unshift(l) : rings.push(l);
        } else if (has('LineString') && l.length > 1) mark.shapes.push({ type: 'LineString', coordinates: l });
        else if (has('Point') && l[0]) mark.shapes.push({ type: 'Point', coordinates: l[0] });
      }
      taking = null;
      if (name === 'Polygon' && rings.length) mark.shapes.push({ type: 'Polygon', coordinates: rings });
      if (name === 'Placemark') {
        if (!mark.shapes.length) skipped++;
        for (const shape of mark.shapes) things.push({ shape, cells: mark.cells });
        if (things.length > LIMITS.rows) no('rows');
        mark = null;
      }
    },
  });
  if (!isKml) no('kind');
  const head = [...keys.keys()];
  const used = head.map((_, i) => things.some((t) => t.cells[i] != null));
  const keep = <T,>(l: readonly T[]) => l.filter((_, i) => used[i]);
  return rowsOf(keep(head), things.map((t) => ({ ...t, cells: keep(head.map((_, i) => t.cells[i] ?? null)) })), skipped);
}

/* ---- Shapefile ---- */

/** ESRI Shapefile Technical Description, 1998; heights and measures are passed over. */
function shapesOf(b: Uint8Array, turn: Turned | null): { list: (Geometry[] | null)[]; bare: boolean } {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  if (b.length < 100 || v.getUint32(0) !== 9994) no('broken');
  const list: (Geometry[] | null)[] = [];
  let total = 0;
  const point = (at: number): LngLat | null => {
    if (++total > POINTS) no('rows');
    const [x, y] = [v.getFloat64(at, true), v.getFloat64(at + 8, true)];
    const p: LngLat | null = turn ? turn([x, y]) : [x, y];
    return p && Math.abs(p[0]) <= 180.0001 && Math.abs(p[1]) <= 90.0001 ? p : null;
  };
  let outside = 0;
  for (let at = 100; at + 12 <= b.length; ) {
    const size = v.getUint32(at + 4) * 2;
    const from = at + 8;
    at = from + size;
    if (at > b.length || size < 4) no('broken');
    const kind = v.getUint32(from, true) % 10;
    if (list.length > LIMITS.rows) no('rows');
    if (!kind) {
      list.push(null);
      continue;
    }
    if (kind === 1) {
      const p = size >= 20 ? point(from + 4) : null;
      if (!p) outside++;
      list.push(p && [{ type: 'Point', coordinates: p }]);
      continue;
    }
    if (kind === 8) {
      const n = v.getUint32(from + 36, true);
      if (40 + n * 16 > size) no('broken');
      list.push(Array.from({ length: n }, (_, i) => point(from + 40 + i * 16)).flatMap((p) => (p ? [{ type: 'Point' as const, coordinates: p }] : [])));
      continue;
    }
    if (kind !== 3 && kind !== 5) no('kind');
    const [parts, n] = [v.getUint32(from + 36, true), v.getUint32(from + 40, true)];
    if (44 + parts * 4 + n * 16 > size) no('broken');
    const starts = Array.from({ length: parts }, (_, i) => v.getUint32(from + 44 + i * 4, true));
    const lines = starts.map((s, i) => {
      const end = starts[i + 1] ?? n;
      if (end > n || s > end) no('broken');
      return Array.from({ length: end - s }, (_, k) => point(from + 44 + parts * 4 + (s + k) * 16)).filter((p) => p !== null);
    });
    if (lines.some((l) => !l.length)) outside++;
    if (kind === 3) {
      list.push(lines.filter((l) => l.length > 1).map((coordinates) => ({ type: 'LineString', coordinates })));
      continue;
    }
    // Outer rings go clockwise, holes the other way and belong to the ring before them.
    const areas: LngLat[][][] = [];
    for (const r of lines.filter((l) => l.length > 3)) {
      const turned = r.reduce((s, p, i) => s + (i ? (p[0] - r[i - 1]![0]) * (p[1] + r[i - 1]![1]) : 0), 0);
      if (turned > 0 || !areas.length) areas.push([r]);
      else areas.at(-1)!.push(r);
    }
    list.push(areas.map((coordinates) => ({ type: 'Polygon', coordinates })));
  }
  // Metres that nobody has said the projection of.
  return { list, bare: outside > list.length / 2 };
}
function tableOf(b: Uint8Array, words: string | null): { head: string[]; rows: (Cell[] | null)[] } {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const [count, start, size] = [v.getUint32(4, true), v.getUint16(8, true), v.getUint16(10, true)];
  const named = /^(?:cp|windows-|ansi\s*)?(\d{3,5})$/i.exec(words?.trim() ?? '')?.[1];
  const code = /utf-?8|65001/i.test(words ?? '') ? 'utf-8' : named === '866' || b[29] === 0x26 ? 'ibm866' : named === '1251' || b[29] === 0xc9 ? 'windows-1251' : named === '1252' ? 'windows-1252' : null;
  const text = (from: number, to: number) => (code ? new TextDecoder(code).decode(b.subarray(from, to)) : decode(b.slice(from, to))).replace(/\0.*$/s, '').trim();
  const fields: { name: string; type: string; at: number; size: number }[] = [];
  let at = 1;
  for (let f = 32; f + 32 <= start && b[f] !== 0x0d; f += 32) {
    fields.push({ name: text(f, f + 11), type: String.fromCharCode(b[f + 11]!), at, size: b[f + 16]! });
    at += b[f + 16]!;
  }
  if (!size || count > 2_000_000 || fields.length > LIMITS.columns) no('broken');
  const rows: (Cell[] | null)[] = [];
  for (let i = 0; i < count && start + (i + 1) * size <= b.length; i++) {
    if (i > LIMITS.rows) no('rows');
    const from = start + i * size;
    // An asterisk: the record is deleted, and its place in the order stays.
    if (b[from] === 0x2a) {
      rows.push(null);
      continue;
    }
    rows.push(
      fields.map((f): Cell => {
        const s = text(from + f.at, from + f.at + f.size);
        if (!s || /^\*+$/.test(s)) return null;
        if (f.type === 'N' || f.type === 'F') return Number.isFinite(Number(s)) ? Number(s) : null;
        if (f.type === 'D') return /^[12]\d{7}$/.test(s) ? `${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6)}` : null;
        if (f.type === 'L') return /[YTyt]/.test(s) ? 'TRUE' : /[NFnf]/.test(s) ? 'FALSE' : null;
        return s;
      }),
    );
  }
  return { head: fields.map((f) => f.name), rows };
}
function shapeRaw(shp: Uint8Array, dbf: Uint8Array | null, prj: string | null, cpg: string | null): Raw {
  const turn = prj ? turnerOf(prj) : null;
  if (prj && !turn) no('projection');
  const { list, bare } = shapesOf(shp, turn);
  if (bare) no('projection');
  const table = dbf && tableOf(dbf, cpg);
  let skipped = 0;
  const things = list.flatMap((g, i): Thing[] => {
    const cells = table ? table.rows[i] : [];
    // A deleted record is not a thing without a place.
    if (table && cells === null) return [];
    if (!g?.length) skipped++;
    return (g ?? []).map((shape) => ({ shape, cells: cells ?? [] }));
  });
  return rowsOf(table?.head ?? [], things, skipped, prj ? undefined : 'noProjection');
}
export const readShape = async (shp: Uint8Array, dbf: Uint8Array | null, prj: string | null, cpg: string | null): Promise<Book> => one(shapeRaw(shp, dbf, prj, cpg));

/** KMZ, or a ZIP with one or more shapefiles: each is a sheet. */
export async function readArchive(zip: Zip): Promise<Book> {
  const names = [...zip.all.keys()].filter((n) => !/^__MACOSX\/|\/\._/.test(n));
  const kml = names.filter((n) => /\.kml$/i.test(n)).sort((a, b) => Number(/^doc\.kml$/i.test(b)) - Number(/^doc\.kml$/i.test(a)) || a.length - b.length)[0];
  if (kml) return one(kmlRaw((await zip.text(kml))!.trimStart()));
  return shapeBook(names, (n) => zip.bytes(n), () => zip.renew());
}
function shapeBook(names: readonly string[], bytes: (name: string) => Promise<Uint8Array | null>, renew = () => {}): Promise<Book> {
  const main = names.filter((n) => /\.shp$/i.test(n));
  const beside = (n: string, ext: string) => names.find((x) => x.toLowerCase() === `${n.slice(0, -4)}.${ext}`.toLowerCase());
  const words = async (n: string | undefined) => (n ? decode((await bytes(n))!) : null);
  return bookOf(main.map((n) => n.replace(/^.*\//, '').slice(0, -4)), async (i) => {
    renew();
    const n = main[i]!;
    const dbf = beside(n, 'dbf');
    return shapeRaw((await bytes(n))!, dbf ? await bytes(dbf) : null, await words(beside(n, 'prj')), await words(beside(n, 'cpg')));
  });
}
/** The parts of a shapefile that were dropped beside each other. */
export const readParts = (parts: ReadonlyMap<string, Uint8Array>) => shapeBook([...parts.keys()], async (n) => parts.get(n) ?? null);

/** Opens on the first sheet that can be read; what is wrong with all of them is said of the first. */
export async function bookOf(sheets: readonly string[], rows: (sheet: number) => Promise<Raw>): Promise<Book> {
  let wrong: unknown = null;
  for (let i = 0; i < Math.min(20, sheets.length); i++) {
    try {
      const raw = await rows(i);
      return { sheets, first: i, rows: async (n) => (n === i ? raw : rows(n)) };
    } catch (e) {
      wrong ??= e;
    }
  }
  if (wrong) throw wrong;
  return no('empty');
}

/* ---- GeoPackage: OGC 12-128, a database of SQLite ---- */

export async function readGeoPackage(b: Uint8Array): Promise<Book> {
  const db = new Database(b);
  const contents = db.rows('gpkg_contents');
  if (!contents) no('kind');
  const columns = db.rows('gpkg_geometry_columns') ?? [];
  const systems = db.rows('gpkg_spatial_ref_sys') ?? [];
  const tables = columns.map((c) => ({ name: String(c.table_name), column: String(c.column_name), srs: Number(c.srs_id) }));
  if (!tables.length) no('nopoints');
  return bookOf(tables.map((t) => String(contents!.find((c) => c.table_name === t.name)?.identifier || t.name)), async (i) => {
    const t = tables[i]!;
    const system = systems.find((s) => Number(s.srs_id) === t.srs);
    const turn = turnerOf(String(system?.definition ?? ''), String(system?.organization ?? '').toUpperCase() === 'EPSG' ? Number(system?.organization_coordsys_id) : t.srs);
    if (!turn) no('projection');
    const rows = db.rows(t.name, LIMITS.rows + 1);
    if (!rows) no('broken');
    if (rows!.length > LIMITS.rows) no('rows');
    const head = (db.columns(t.name) ?? []).filter((c) => c !== t.column);
    if (head.length > LIMITS.columns) no('wide');
    let [skipped, points] = [0, 0];
    const things = rows!.flatMap((r): Thing[] => {
      const g = r[t.column];
      const shapes = g instanceof Uint8Array ? wkb(g, turn!, () => ++points > POINTS && no('rows')) : [];
      if (!shapes.length) skipped++;
      const cells = head.map((c): Cell => {
        const v = r[c];
        return typeof v === 'number' ? v : typeof v === 'string' ? v.trim().slice(0, 2000) || null : null;
      });
      return shapes.map((shape) => ({ shape, cells }));
    });
    return rowsOf(head, things, skipped);
  });
}
/** The binary of a GeoPackage: a head, then well-known binary. Curves are not read. */
function wkb(b: Uint8Array, turn: Turned, count: () => void): Geometry[] {
  if (b[0] !== 0x47 || b[1] !== 0x50) return [];
  const flags = b[3]!;
  const envelope = [0, 32, 48, 48, 64][(flags >> 1) & 7];
  if (envelope === undefined || flags & 0x10) return [];
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 8 + envelope;
  const out: Geometry[] = [];
  const read = (depth: number) => {
    if (depth > 8) no('broken');
    const little = v.getUint8(at) === 1;
    const code = v.getUint32(at + 1, little);
    at += 5;
    const kind = code % 1000 & 0xff;
    const flat = code & 0xe0000000 ? 2 + (code & 0x80000000 ? 1 : 0) + (code & 0x40000000 ? 1 : 0) : [2, 3, 3, 4][Math.floor((code & 0xffff) / 1000)] ?? 2;
    const n = () => {
      const x = v.getUint32(at, little);
      at += 4;
      if (x > b.length) no('broken');
      return x;
    };
    const point = (): LngLat | null => {
      count();
      const p: LngLat = [v.getFloat64(at, little), v.getFloat64(at + 8, little)];
      at += flat * 8;
      return Number.isFinite(p[0]) ? turn(p) : null;
    };
    const line = () => Array.from({ length: n() }, point).filter((p) => p !== null);
    if (kind === 1) {
      const p = point();
      if (p) out.push({ type: 'Point', coordinates: p });
    } else if (kind === 2) {
      const l = line();
      if (l.length > 1) out.push({ type: 'LineString', coordinates: l });
    } else if (kind === 3) {
      const rings = Array.from({ length: n() }, line).filter((r) => r.length > 3);
      if (rings.length) out.push({ type: 'Polygon', coordinates: rings });
    } else if (kind >= 4 && kind <= 7) for (let i = n(); i > 0; i--) read(depth + 1);
  };
  read(0);
  return out;
}
export { unpacker };
