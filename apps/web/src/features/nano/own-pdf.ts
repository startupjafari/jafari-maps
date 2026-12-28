import { type Book, inflate, LIMITS, no } from './own-read';

/*
 * The words of a PDF: ISO 32000-1. Only text that the file itself can put into letters is taken; a scan is a picture, and a font without a
 * table of letters is a riddle: then it says so instead of giving a guess. Tables lose their columns: what is read is lines.
 */

type Name = { name: string };
type Ref = { ref: number };
type Dict = { [key: string]: Obj };
type Obj = number | string | boolean | null | Name | Ref | Obj[] | Dict | { op: string };
interface Stream {
  dict: Dict;
  from: number;
  to: number;
}
const isDict = (o: Obj | undefined): o is Dict => typeof o === 'object' && o !== null && !Array.isArray(o) && !('name' in o && typeof o.name === 'string' && Object.keys(o).length === 1) && !('ref' in o && typeof o.ref === 'number') && !('op' in o && typeof o.op === 'string');
const nameOf = (o: Obj | undefined) => (typeof o === 'object' && o !== null && 'name' in o && typeof o.name === 'string' ? o.name : null);

const latin = (b: Uint8Array) => {
  const out: string[] = [];
  for (let i = 0; i < b.length; i += 8192) out.push(String.fromCharCode(...b.subarray(i, i + 8192)));
  return out.join('');
};
const SPACE = /[\0\t\n\f\r ]/;
const END = /[\0\t\n\f\r ()<>[\]{}/%]/;
const PAIRS: Record<string, string> = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f' };

/** Reads objects and operators one after another. A string is of bytes, one letter for each. */
class Reader {
  constructor(readonly s: string, public at = 0) {}
  private skip() {
    for (;;) {
      while (this.at < this.s.length && SPACE.test(this.s[this.at]!)) this.at++;
      if (this.s[this.at] !== '%') return;
      while (this.at < this.s.length && !/[\r\n]/.test(this.s[this.at]!)) this.at++;
    }
  }
  /** `undefined`: the end. */
  next(depth = 0): Obj | undefined {
    if (depth > 60) no('broken');
    this.skip();
    const { s } = this;
    const c = s[this.at];
    if (c === undefined) return undefined;
    if (c === '/') {
      let to = this.at + 1;
      while (to < s.length && !END.test(s[to]!)) to++;
      const name = s.slice(this.at + 1, to).replace(/#([\da-f]{2})/gi, (_, h: string) => String.fromCharCode(parseInt(h, 16)));
      this.at = to;
      return { name };
    }
    if (c === '(') return this.words();
    if (c === '<' && s[this.at + 1] === '<') {
      this.at += 2;
      const out: Dict = Object.create(null) as Dict;
      for (;;) {
        const k = this.next(depth + 1);
        if (k === undefined || (typeof k === 'object' && k !== null && 'op' in k && k.op === '>>')) return out;
        const key = nameOf(k);
        if (key === null) continue;
        const v = this.next(depth + 1);
        if (v === undefined) return out;
        if (typeof v === 'object' && v !== null && 'op' in v && v.op === '>>') return out;
        out[key] = v;
      }
    }
    if (c === '<') {
      const to = s.indexOf('>', this.at);
      if (to < 0) return undefined;
      const hex = s.slice(this.at + 1, to).replace(/[^\da-f]/gi, '');
      this.at = to + 1;
      return (hex.length % 2 ? `${hex}0` : hex).replace(/../g, (h) => String.fromCharCode(parseInt(h, 16)));
    }
    if (c === '>' && s[this.at + 1] === '>') return (this.at += 2), { op: '>>' };
    if (c === '[') {
      this.at++;
      const out: Obj[] = [];
      for (;;) {
        const v = this.next(depth + 1);
        if (v === undefined || (typeof v === 'object' && v !== null && 'op' in v && v.op === ']')) return out;
        out.push(v);
      }
    }
    if (c === ']' || c === '{' || c === '}' || c === ')' || c === '>') return this.at++, { op: c };
    let to = this.at;
    while (to < s.length && !END.test(s[to]!)) to++;
    const w = s.slice(this.at, to);
    this.at = to;
    if (/^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(w)) {
      const ref = /^\d+$/.test(w) ? /^\s+\d+\s+R(?![\w])/.exec(s.slice(to, to + 24)) : null;
      if (ref) return (this.at += ref[0].length), { ref: Number(w) };
      return Number(w);
    }
    return w === 'true' ? true : w === 'false' ? false : w === 'null' ? null : { op: w };
  }
  private words(): string {
    const { s } = this;
    let out = '';
    let depth = 1;
    for (this.at++; this.at < s.length; this.at++) {
      const c = s[this.at]!;
      if (c === '\\') {
        const n = s[++this.at] ?? '';
        const eight = /^[0-7]{1,3}/.exec(s.slice(this.at, this.at + 3))?.[0];
        if (eight) {
          out += String.fromCharCode(parseInt(eight, 8) & 255);
          this.at += eight.length - 1;
        } else if (n === '\r') this.at += s[this.at + 1] === '\n' ? 1 : 0;
        else if (n !== '\n') out += PAIRS[n] ?? n;
        continue;
      }
      if (c === '(') depth++;
      if (c === ')' && !--depth) {
        this.at++;
        break;
      }
      out += c;
    }
    return out;
  }
}

interface Font {
  bytes: 1 | 2;
  letter(code: number): string | null;
  /** In thousandths of the size. */
  wide(code: number): number;
}
type Matrix = [number, number, number, number, number, number];
const times = (a: Matrix, b: Matrix): Matrix => [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3], a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]];
interface Run {
  x: number;
  y: number;
  end: number;
  size: number;
  text: string;
}
const utf16 = (s: string) => {
  let out = '';
  for (let i = 0; i + 1 < s.length; i += 2) out += String.fromCharCode(s.charCodeAt(i) * 256 + s.charCodeAt(i + 1));
  return out;
};
const codeOf = (s: string) => [...s].reduce((n, c) => n * 256 + c.charCodeAt(0), 0);
const PAGES = 400;

class File {
  private readonly s: string;
  private readonly objects = new Map<number, Obj | Stream>();
  private left = LIMITS.unpacked;
  constructor(private readonly b: Uint8Array) {
    this.s = latin(b);
  }
  /** Every object of the file by its number, a later one instead of an earlier: so the table of places, which is often spoiled, is not needed. */
  async open() {
    const { s } = this;
    if (/\/Encrypt\s+\d+\s+\d+\s+R|\/Encrypt\s*<</.test(s)) no('locked');
    const packs: Stream[] = [];
    const mark = /(?<!\d)(\d{1,8})\s+\d{1,5}\s+obj(?![a-z])/g;
    for (let m = mark.exec(s); m; m = mark.exec(s)) {
      const r = new Reader(s, mark.lastIndex);
      const o = r.next();
      if (o === undefined) continue;
      const after = /^\s*stream(?:\r\n|\n|\r)/.exec(s.slice(r.at, r.at + 40));
      if (isDict(o) && after) {
        const from = r.at + after[0].length;
        const said = (o as Dict).Length;
        let to = typeof said === 'number' && /^\s*endstream/.test(s.slice(from + said, from + said + 20)) ? from + said : s.indexOf('endstream', from);
        if (to < 0) to = s.length;
        const stream: Stream = { dict: o as Dict, from, to };
        this.objects.set(Number(m[1]), stream);
        if (nameOf(stream.dict.Type) === 'ObjStm') packs.push(stream);
        mark.lastIndex = to;
      } else {
        this.objects.set(Number(m[1]), o);
        mark.lastIndex = Math.max(mark.lastIndex, r.at);
      }
    }
    const inPacks = new Map<number, Obj>();
    for (const p of packs) {
      const text = await this.text(p);
      const [n, first] = [Number(this.get(p.dict.N)), Number(this.get(p.dict.First))];
      if (text === null || !(n > 0) || !(first > 0)) continue;
      const head = new Reader(text);
      const places = Array.from({ length: Math.min(n, 100_000) }, () => [Number(head.next()), Number(head.next())] as const);
      for (const [id, at] of places) {
        const o = new Reader(text, first + at).next();
        if (o !== undefined) inPacks.set(id, o);
      }
    }
    for (const [id, o] of inPacks) if (!this.objects.has(id)) this.objects.set(id, o);
  }
  private stream(o: Obj | undefined): Stream | null {
    const x = typeof o === 'object' && o !== null && 'ref' in o && typeof o.ref === 'number' ? this.objects.get(o.ref) : null;
    return x && typeof x === 'object' && 'from' in x && 'dict' in x ? (x as Stream) : null;
  }
  get(o: Obj | undefined, depth = 0): Obj | undefined {
    if (typeof o !== 'object' || o === null || !('ref' in o) || typeof o.ref !== 'number') return o;
    const x = this.objects.get(o.ref);
    if (x === undefined || depth > 20) return undefined;
    return typeof x === 'object' && x !== null && 'from' in x && 'dict' in x ? (x as Stream).dict : this.get(x as Obj, depth + 1);
  }
  private dict(o: Obj | undefined): Dict | null {
    const x = this.get(o);
    return isDict(x) ? x : null;
  }
  private list(o: Obj | undefined): Obj[] {
    const x = this.get(o);
    return Array.isArray(x) ? x : x === undefined || x === null ? [] : [x];
  }
  /** `null`: packed in a way that is for pictures. */
  private async text({ dict, from, to }: Stream): Promise<string | null> {
    let data: Uint8Array = this.b.slice(from, to);
    for (const f of this.list(dict.Filter)) {
      const name = nameOf(this.get(f));
      if (name === 'FlateDecode' || name === 'Fl') {
        const out = await inflate(data as Uint8Array<ArrayBuffer>, 'deflate', this.left).catch((e: unknown) => (e instanceof Error && 'fault' in e ? Promise.reject(e) : null));
        if (!out) return null;
        this.left -= out.length;
        data = out;
      } else if (name === 'ASCIIHexDecode' || name === 'AHx') data = Uint8Array.from((new Reader(`<${latin(data).replace(/>[\s\S]*$/, '')}>`).next() as string) ?? '', (c) => c.charCodeAt(0));
      else if (name === 'ASCII85Decode' || name === 'A85') data = ascii85(latin(data));
      else return null;
    }
    return latin(data);
  }

  private readonly fonts = new Map<Obj, Promise<Font>>();
  private font(o: Obj): Promise<Font> {
    const d = this.dict(o);
    const key = d ?? o;
    let f = this.fonts.get(key);
    if (!f) this.fonts.set(key, (f = this.readFont(d ?? {})));
    return f;
  }
  private async readFont(d: Dict): Promise<Font> {
    const map = new Map<number, string>();
    const to = this.stream(d.ToUnicode);
    const cmap = to && (await this.text(to));
    if (cmap) {
      const r = new Reader(cmap);
      const stack: Obj[] = [];
      for (let o = r.next(); o !== undefined; o = r.next()) {
        const op = typeof o === 'object' && o !== null && 'op' in o ? o.op : null;
        if (op === null) {
          stack.push(o);
          continue;
        }
        if (op === 'endbfchar') for (let i = 0; i + 1 < stack.length; i += 2) typeof stack[i] === 'string' && typeof stack[i + 1] === 'string' && map.set(codeOf(stack[i] as string), utf16(stack[i + 1] as string));
        if (op === 'endbfrange')
          for (let i = 0; i + 2 < stack.length; i += 3) {
            const [a, b, c] = [stack[i], stack[i + 1], stack[i + 2]];
            if (typeof a !== 'string' || typeof b !== 'string') continue;
            const [from, end] = [codeOf(a), Math.min(codeOf(b), codeOf(a) + 65_535)];
            for (let k = from; k <= end; k++) {
              if (Array.isArray(c)) {
                const x = c[k - from];
                if (typeof x === 'string') map.set(k, utf16(x));
              } else if (typeof c === 'string') {
                const s = utf16(c);
                map.set(k, s.slice(0, -1) + String.fromCharCode(s.charCodeAt(s.length - 1) + k - from));
              }
            }
          }
        stack.length = 0;
      }
    }
    const wide = new Map<number, number>();
    if (nameOf(this.get(d.Subtype)) === 'Type0') {
      const child = this.dict(this.list(d.DescendantFonts)[0]);
      const w = this.list(child?.W);
      for (let i = 0; i < w.length; ) {
        const [from, second] = [Number(this.get(w[i])), this.get(w[i + 1])];
        if (Array.isArray(second)) {
          second.forEach((x, k) => wide.set(from + k, Number(this.get(x))));
          i += 2;
        } else {
          for (let k = from; k <= Math.min(Number(second), from + 65_535); k++) wide.set(k, Number(this.get(w[i + 2])));
          i += 3;
        }
      }
      const usual = this.get(child?.DW);
      return { bytes: 2, letter: (c) => map.get(c) ?? null, wide: (c) => wide.get(c) ?? (typeof usual === 'number' ? usual : 1000) };
    }
    const first = Number(this.get(d.FirstChar) ?? 0);
    this.list(d.Widths).forEach((x, i) => wide.set(first + i, Number(this.get(x))));
    const encoding = this.get(d.Encoding);
    const names = new Map<number, string>();
    if (isDict(encoding)) {
      let k = 0;
      for (const x of this.list((encoding as Dict).Differences)) {
        const v = this.get(x);
        if (typeof v === 'number') k = v;
        else names.set(k++, nameOf(v) ?? '');
      }
    }
    // A font with a table of its own letters says nothing by the usual one.
    const symbolic = (Number(this.get(this.dict(d.FontDescriptor)?.Flags) ?? 32) & 4) !== 0 && encoding === undefined;
    const west = new TextDecoder(nameOf(encoding) === 'MacRomanEncoding' ? 'macintosh' : 'windows-1252');
    return {
      bytes: 1,
      letter(c) {
        const own = map.get(c);
        if (own !== undefined) return own;
        const named = names.get(c);
        if (named !== undefined) return glyph(named);
        return symbolic || (map.size && c > 32) ? null : west.decode(Uint8Array.of(c));
      },
      wide: (c) => wide.get(c) ?? 500,
    };
  }

  private pages(): { page: Dict; resources: Obj | undefined }[] {
    const out: { page: Dict; resources: Obj | undefined }[] = [];
    const seen = new Set<Obj>();
    const visit = (o: Obj | undefined, resources: Obj | undefined, depth: number) => {
      const d = this.dict(o);
      if (!d || seen.has(d) || depth > 40 || out.length >= PAGES) return;
      seen.add(d);
      const own = d.Resources ?? resources;
      if (d.Kids) for (const k of this.list(d.Kids)) visit(k, own, depth + 1);
      else out.push({ page: d, resources: own });
    };
    for (const o of [...this.objects.values()].reverse()) if (isDict(o as Obj) && nameOf((o as Dict).Type) === 'Catalog') {
      visit((o as Dict).Pages, undefined, 0);
      if (out.length) return out;
    }
    // Without a tree the pages stand in the order they were written.
    for (const o of this.objects.values()) if (isDict(o as Obj) && nameOf((o as Dict).Type) === 'Page') visit(o as Obj, undefined, 0);
    return out;
  }

  private riddles = 0;
  private read = 0;
  private async content(text: string, resources: Dict | null, ctm: Matrix, runs: Run[], depth: number) {
    const r = new Reader(text);
    const fonts = this.dict(resources?.Font);
    const forms = this.dict(resources?.XObject);
    const saved: Matrix[] = [];
    let [tm, line]: [Matrix, Matrix] = [[1, 0, 0, 1, 0, 0], [1, 0, 0, 1, 0, 0]];
    let [font, size, lead, gap, word, scale, rise]: [Font | null, number, number, number, number, number, number] = [null, 1, 0, 0, 0, 1, 0];
    const args: Obj[] = [];
    const n = (i: number) => (typeof args[i] === 'number' ? (args[i] as number) : 0);
    const move = (x: number, y: number) => (tm = line = times([1, 0, 0, 1, x, y], line));
    const show = (s: string) => {
      if (!font) return;
      let out = '';
      const from = times(tm, ctm);
      for (let i = 0; i + font.bytes <= s.length; i += font.bytes) {
        const code = font.bytes === 2 ? s.charCodeAt(i) * 256 + s.charCodeAt(i + 1) : s.charCodeAt(i);
        const c = font.letter(code);
        if (c === null) this.riddles++;
        else {
          this.read++;
          out += c;
        }
        const step = ((font.wide(code) / 1000) * size + gap + (code === 32 && font.bytes === 1 ? word : 0)) * scale;
        tm = times([1, 0, 0, 1, step, 0], tm);
      }
      const to = times(tm, ctm);
      if (out) runs.push({ x: from[4], y: from[5] + rise, end: to[4], size: Math.abs(size * Math.hypot(from[2], from[3])) || 1, text: out });
    };
    for (let o = r.next(); o !== undefined; o = r.next()) {
      const op = typeof o === 'object' && o !== null && !Array.isArray(o) && 'op' in o && typeof o.op === 'string' ? o.op : null;
      if (op === null) {
        if (args.length < 64) args.push(o);
        continue;
      }
      if (op === 'q') saved.push(ctm);
      else if (op === 'Q') ctm = saved.pop() ?? ctm;
      else if (op === 'cm') ctm = times([n(0), n(1), n(2), n(3), n(4), n(5)], ctm);
      else if (op === 'BT') tm = line = [1, 0, 0, 1, 0, 0];
      else if (op === 'Tf') {
        const f = fonts?.[nameOf(args[0]) ?? ''];
        font = f === undefined ? null : await this.font(f);
        size = n(1);
      } else if (op === 'Td') move(n(0), n(1));
      else if (op === 'TD') {
        lead = -n(1);
        move(n(0), n(1));
      } else if (op === 'Tm') tm = line = [n(0), n(1), n(2), n(3), n(4), n(5)];
      else if (op === 'T*') move(0, -lead);
      else if (op === 'TL') lead = n(0);
      else if (op === 'Tc') gap = n(0);
      else if (op === 'Tw') word = n(0);
      else if (op === 'Tz') scale = n(0) / 100;
      else if (op === 'Ts') rise = n(0);
      else if (op === 'Tj' && typeof args[0] === 'string') show(args[0]);
      else if (op === "'" || op === '"') {
        if (op === '"') [word, gap] = [n(0), n(1)];
        move(0, -lead);
        const s = args.at(-1);
        if (typeof s === 'string') show(s);
      } else if (op === 'TJ' && Array.isArray(args[0])) {
        for (const x of args[0]) typeof x === 'string' ? show(x) : typeof x === 'number' && (tm = times([1, 0, 0, 1, (-x / 1000) * size * scale, 0], tm));
      } else if (op === 'Do' && depth < 5) {
        const form = this.stream(forms?.[nameOf(args[0]) ?? '']);
        if (form && nameOf(this.get(form.dict.Subtype)) === 'Form') {
          const m = this.list(form.dict.Matrix).map(Number) as Matrix;
          const inside = await this.text(form);
          if (inside) await this.content(inside, this.dict(form.dict.Resources) ?? resources, m.length === 6 ? times(m, ctm) : ctm, runs, depth + 1);
        }
      } else if (op === 'BI') {
        // A picture among the words: its bytes are not operators.
        const end = /[\s]EI(?=[\s]|$)/g;
        end.lastIndex = r.at;
        r.at = end.exec(text) ? end.lastIndex : text.length;
      }
      args.length = 0;
    }
  }

  async lines(): Promise<string[]> {
    const out: string[] = [];
    for (const { page, resources } of this.pages()) {
      const runs: Run[] = [];
      const parts: string[] = [];
      const own = this.get(page.Contents);
      for (const c of Array.isArray(own) ? own : [page.Contents]) {
        const s = this.stream(c);
        parts.push((s && (await this.text(s))) ?? '');
      }
      await this.content(parts.join('\n'), this.dict(resources), [1, 0, 0, 1, 0, 0], runs, 0);
      out.push(...linesOf(runs));
    }
    if (this.riddles > (this.riddles + this.read) * 0.1 || !this.read) no('scan');
    return out;
  }
}
/** From the top down and from the left to the right; a gap wider than a fifth of the letters is a space. */
function linesOf(runs: Run[]): string[] {
  const rows: Run[][] = [];
  for (const r of [...runs].sort((a, b) => b.y - a.y)) {
    const last = rows.at(-1);
    if (last && Math.abs(last[0]!.y - r.y) < Math.max(1, Math.min(last[0]!.size, r.size) * 0.45)) last.push(r);
    else rows.push([r]);
  }
  return rows.map((row) => {
    let [text, end] = ['', -Infinity];
    for (const r of row.sort((a, b) => a.x - b.x)) {
      const wide = r.x - end;
      text += end > -Infinity && wide > r.size * 0.18 ? (wide > r.size * 2.5 ? '   ' : ' ') + r.text : r.text;
      end = r.end;
    }
    return text.trimEnd();
  });
}
/** `/afii10017` is А, `/uni0410` as well. */
function glyph(name: string): string | null {
  const uni = /^uni([\dA-F]{4})/i.exec(name) ?? /^u([\dA-F]{4,6})$/i.exec(name);
  if (uni) return String.fromCodePoint(parseInt(uni[1]!, 16));
  if (/^[A-Za-z]$/.test(name)) return name;
  const afii = Number(/^afii(\d{5})$/.exec(name)?.[1] ?? 0);
  if (afii >= 10017 && afii <= 10022) return String.fromCharCode(0x410 + afii - 10017);
  if (afii === 10023) return 'Ё';
  if (afii >= 10024 && afii <= 10049) return String.fromCharCode(0x416 + afii - 10024);
  if (afii >= 10065 && afii <= 10070) return String.fromCharCode(0x430 + afii - 10065);
  if (afii === 10071) return 'ё';
  if (afii >= 10072 && afii <= 10097) return String.fromCharCode(0x436 + afii - 10072);
  return SIGNS[name] ?? null;
}
const SIGNS: Record<string, string> = Object.fromEntries('space  |comma ,|period .|hyphen -|slash /|colon :|semicolon ;|parenleft (|parenright )|zero 0|one 1|two 2|three 3|four 4|five 5|six 6|seven 7|eight 8|nine 9|quotedblleft “|quotedblright ”|guillemotleft «|guillemotright »|endash –|emdash —|numbersign #|percent %|plus +|at @|underscore _|quotesingle \'|quoteright ’|afii61352 №|ampersand &|exclam !|question ?'.split('|').map((x) => [x.slice(0, x.indexOf(' ')), x.slice(x.indexOf(' ') + 1)]));
function ascii85(s: string): Uint8Array {
  const out: number[] = [];
  let [n, k] = [0, 0];
  for (const c of s) {
    if (c === '~') break;
    if (c === 'z' && !k) out.push(0, 0, 0, 0);
    const v = c.charCodeAt(0) - 33;
    if (v < 0 || v > 84) continue;
    n = n * 85 + v;
    if (++k < 5) continue;
    out.push((n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255);
    [n, k] = [0, 0];
  }
  if (k > 1) {
    for (let i = k; i < 5; i++) n = n * 85 + 84;
    out.push(...[(n / 2 ** 24) & 255, (n / 65_536) & 255, (n / 256) & 255].slice(0, k - 1));
  }
  return Uint8Array.from(out);
}

export async function pdfLines(b: Uint8Array): Promise<string[]> {
  const f = new File(b);
  await f.open();
  return f.lines();
}
export async function readPdf(b: Uint8Array): Promise<Book> {
  const { readText } = await import('./own-doc');
  return readText((await pdfLines(b)).join('\n'));
}
