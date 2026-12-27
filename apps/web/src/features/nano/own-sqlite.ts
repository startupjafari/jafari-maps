import { no } from './own-read';

/* Reads the tables of an SQLite 3 file: https://www.sqlite.org/fileformat2.html. No SQL, no indexes, nothing is written. */

type Value = number | string | Uint8Array | null;
export type Record_ = Record<string, Value>;

export class Database {
  private readonly v: DataView;
  private readonly size: number;
  private readonly usable: number;
  private readonly words: TextDecoder;
  private readonly tables = new Map<string, { root: number; columns: string[]; key: number }>();

  constructor(private readonly b: Uint8Array) {
    if (b.length < 512) no('broken');
    this.v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    this.size = this.v.getUint16(16) === 1 ? 65_536 : this.v.getUint16(16);
    if (this.size < 512 || this.size & (this.size - 1)) no('broken');
    this.usable = this.size - b[20]!;
    this.words = new TextDecoder(['utf-8', 'utf-8', 'utf-16le', 'utf-16be'][this.v.getUint32(56)] ?? 'utf-8');
    for (const [, r] of this.walk(1, 10_000)) {
      const [type, name, , root, sql] = r;
      if (type !== 'table' || typeof name !== 'string' || typeof root !== 'number' || typeof sql !== 'string') continue;
      if (/WITHOUT\s+ROWID/i.test(sql)) continue;
      const { columns, key } = columnsOf(sql);
      if (root > 0) this.tables.set(name.toLowerCase(), { root, columns, key });
    }
  }

  columns(table: string): string[] | null {
    return this.tables.get(table.toLowerCase())?.columns ?? null;
  }
  /** `null`: there is no such table. */
  rows(table: string, most = 100_000): Record_[] | null {
    const t = this.tables.get(table.toLowerCase());
    if (!t) return null;
    const out: Record_[] = [];
    for (const [id, r] of this.walk(t.root, most)) out.push(Object.fromEntries(t.columns.map((c, i) => [c, i === t.key && r[i] == null ? id : (r[i] ?? null)])));
    return out;
  }

  /** All records of a tree in order, not more than `most`. */
  private *walk(root: number, most: number): Generator<[number, Value[]]> {
    let n = 0;
    const seen = new Set<number>();
    const stack = [root];
    while (stack.length) {
      const page = stack.pop()!;
      // A spoiled file may lead in a circle.
      if (seen.has(page)) no('broken');
      seen.add(page);
      const from = (page - 1) * this.size;
      if (page < 1 || from + this.size > this.b.length) no('broken');
      const head = from + (page === 1 ? 100 : 0);
      const kind = this.b[head];
      const cells = this.v.getUint16(head + 3);
      if (kind === 5) {
        const under = Array.from({ length: cells }, (_, i) => this.v.getUint32(from + this.v.getUint16(head + 12 + i * 2)));
        stack.push(this.v.getUint32(head + 8), ...under.reverse());
        continue;
      }
      if (kind !== 13) no('broken');
      for (let i = 0; i < cells; i++) {
        let at = from + this.v.getUint16(head + 8 + i * 2);
        const [length, a] = this.varint(at);
        const [id, c] = this.varint(a);
        at = c;
        yield [id, this.record(this.payload(at, length))];
        if (++n >= most) return;
      }
    }
  }
  private varint(at: number): [number, number] {
    let n = 0;
    for (let i = 0; i < 9; i++) {
      const x = this.b[at++];
      if (x === undefined) no('broken');
      if (i === 8) return [n * 256 + x!, at];
      n = n * 128 + (x! & 0x7f);
      if (!(x! & 0x80)) return [n, at];
    }
    return [n, at];
  }
  /** What does not fit into a page goes on in a chain of others. */
  private payload(at: number, length: number): Uint8Array {
    if (length > this.b.length) no('broken');
    const most = this.usable - 35;
    if (length <= most) return this.b.subarray(at, at + length);
    const least = Math.floor(((this.usable - 12) * 32) / 255) - 23;
    const k = least + ((length - least) % (this.usable - 4));
    const here = k <= most ? k : least;
    const out = new Uint8Array(length);
    out.set(this.b.subarray(at, at + here));
    let next = this.v.getUint32(at + here);
    for (let n = here; n < length; ) {
      const from = (next - 1) * this.size;
      if (next < 1 || from + this.size > this.b.length) no('broken');
      const part = Math.min(this.usable - 4, length - n);
      out.set(this.b.subarray(from + 4, from + 4 + part), n);
      n += part;
      next = this.v.getUint32(from);
    }
    return out;
  }
  private record(p: Uint8Array): Value[] {
    const v = new DataView(p.buffer, p.byteOffset, p.byteLength);
    const read = (at: number): [number, number] => {
      let n = 0;
      for (let i = 0; i < 9; i++) {
        const x = p[at++];
        if (x === undefined) no('broken');
        n = n * 128 + (x! & 0x7f);
        if (!(x! & 0x80)) break;
      }
      return [n, at];
    };
    const [size, first] = read(0);
    const types: number[] = [];
    for (let at = first; at < size; ) {
      const [t, next] = read(at);
      types.push(t);
      at = next;
    }
    let at = size;
    return types.map((t): Value => {
      const long = t >= 12 ? (t - (t % 2 ? 13 : 12)) / 2 : [0, 1, 2, 3, 4, 6, 8, 8, 0, 0, 0, 0][t]!;
      const from = at;
      at += long;
      if (at > p.length) no('broken');
      if (t === 0) return null;
      if (t === 8 || t === 9) return t - 8;
      if (t === 7) return v.getFloat64(from);
      if (t === 6) return Number(v.getBigInt64(from));
      if (t < 6) {
        let n = v.getInt8(from);
        for (let i = 1; i < long; i++) n = n * 256 + p[from + i]!;
        return n;
      }
      const part = p.subarray(from, at);
      return t % 2 ? this.words.decode(part) : part;
    });
  }
}

/** Names of the columns in `CREATE TABLE`, and which of them is the number of the row. */
export function columnsOf(sql: string): { columns: string[]; key: number } {
  const inner = sql.slice(sql.indexOf('(') + 1, sql.lastIndexOf(')')).replace(/--[^\n]*|\/\*[\s\S]*?\*\//g, ' ');
  const parts: string[] = [];
  let [depth, quote, from] = [0, '', 0];
  for (let i = 0; i <= inner.length; i++) {
    const c = inner[i];
    if (quote) {
      if (c === quote || c === undefined) quote = '';
    } else if (c === '"' || c === "'" || c === '`') quote = c;
    else if (c === '[') quote = ']';
    else if (c === '(') depth++;
    else if (c === ')') depth--;
    else if ((c === ',' && !depth) || c === undefined) {
      parts.push(inner.slice(from, i).trim());
      from = i + 1;
    }
  }
  const columns: string[] = [];
  let key = -1;
  for (const p of parts) {
    const m = /^(?:"((?:[^"]|"")*)"|`([^`]*)`|\[([^\]]*)\]|'([^']*)'|([^\s(]+))\s*([\s\S]*)$/.exec(p);
    if (!m || (m[5] && /^(?:CONSTRAINT|PRIMARY|UNIQUE|CHECK|FOREIGN)$/i.test(m[5]))) {
      const own = /PRIMARY\s+KEY\s*\(\s*["`[]?([^"`\]\s,)]+)["`\]]?\s*(?:ASC|AUTOINCREMENT)?\s*\)/i.exec(p)?.[1];
      if (own) key = parts.findIndex((x) => new RegExp(`^["\`[]?${own.replace(/[^\p{L}\p{N}_]/gu, '.')}["\`\\]]?\\s+INTEGER\\b`, 'iu').test(x));
      continue;
    }
    if (/^INTEGER\b[\s\S]*PRIMARY\s+KEY/i.test(m[6]!)) key = columns.length;
    columns.push((m[1]?.replace(/""/g, '"') ?? m[2] ?? m[3] ?? m[4] ?? m[5])!);
  }
  return { columns, key };
}
