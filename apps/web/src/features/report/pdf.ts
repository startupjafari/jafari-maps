/** A small writer of PDF 1.7: text in embedded TrueType fonts, so that it can be selected and searched in every alphabet the fonts have,
 *  filled shapes and JPEG pictures. Points, from the upper left corner. */

export type FontName = 'text' | 'bold';
export interface Style {
  size?: number;
  font?: FontName;
  color?: string;
  align?: 'left' | 'right';
}

export interface Font {
  bytes: Uint8Array;
  glyph(code: number): number;
  /** Of a glyph, in thousandths of the size. */
  advance(glyph: number): number;
  ascent: number;
  descent: number;
  box: number[];
}

export function readFont(bytes: Uint8Array): Font {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tables = new Map<string, number>();
  for (let i = 0; i < v.getUint16(4); i++) {
    const at = 12 + i * 16;
    tables.set(String.fromCharCode(...bytes.subarray(at, at + 4)), v.getUint32(at + 8));
  }
  const table = (name: string) => {
    const at = tables.get(name);
    if (at === undefined) throw new Error(`The font has no ${name}`);
    return at;
  };
  const [head, hhea, hmtx, cmap] = [table('head'), table('hhea'), table('hmtx'), table('cmap')];
  const em = v.getUint16(head + 18);
  const per = (n: number) => Math.round((n * 1000) / em);
  const metrics = v.getUint16(hhea + 34);
  let map: ((c: number) => number) | null = null;
  for (let i = 0; i < v.getUint16(cmap + 2); i++) {
    const sub = cmap + v.getUint32(cmap + 4 + i * 8 + 4);
    const format = v.getUint16(sub);
    if (format === 12) {
      const n = v.getUint32(sub + 12);
      map = (c) => {
        for (let g = 0; g < n; g++) {
          const at = sub + 16 + g * 12;
          if (c >= v.getUint32(at) && c <= v.getUint32(at + 4)) return v.getUint32(at + 8) + c - v.getUint32(at);
        }
        return 0;
      };
      break;
    }
    if (format === 4) {
      const n = v.getUint16(sub + 6) / 2;
      map = (c) => {
        for (let s = 0; s < n; s++) {
          if (c > v.getUint16(sub + 14 + s * 2)) continue;
          const start = v.getUint16(sub + 16 + n * 2 + s * 2);
          if (c < start) return 0;
          const delta = v.getUint16(sub + 16 + n * 4 + s * 2);
          const where = sub + 16 + n * 6 + s * 2;
          const range = v.getUint16(where);
          if (!range) return (c + delta) & 0xffff;
          const g = v.getUint16(where + range + (c - start) * 2);
          return g ? (g + delta) & 0xffff : 0;
        }
        return 0;
      };
    }
  }
  if (!map) throw new Error('The font has no table of characters');
  return {
    bytes,
    glyph: map,
    advance: (g) => per(v.getUint16(hmtx + Math.min(g, metrics - 1) * 4)),
    ascent: per(v.getInt16(hhea + 4)),
    descent: per(v.getInt16(hhea + 6)),
    box: [36, 38, 40, 42].map((o) => per(v.getInt16(head + o))),
  };
}

/** Width and height of a JPEG, which PDF takes as it is. */
export function jpegSize(b: Uint8Array): { width: number; height: number } {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  for (let at = 2; at + 9 < b.length; ) {
    if (b[at] !== 0xff) break;
    const kind = b[at + 1]!;
    if (kind >= 0xc0 && kind <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(kind)) return { height: v.getUint16(at + 5), width: v.getUint16(at + 7) };
    at += 2 + v.getUint16(at + 2);
  }
  throw new Error('Not a JPEG');
}

const hex = (n: number) => n.toString(16).padStart(4, '0');
const f = (n: number) => String(+n.toFixed(2));
const paint = (c: string) => [1, 3, 5].map((i) => f(parseInt(c.slice(i, i + 2), 16) / 255)).join(' ');

async function deflate(b: Uint8Array): Promise<Uint8Array> {
  const packed = new Blob([b as BlobPart]).stream().pipeThrough(new CompressionStream('deflate'));
  return new Uint8Array(await new Response(packed).arrayBuffer());
}

export class Pdf {
  static readonly WIDTH = 595;
  static readonly HEIGHT = 842;
  private readonly pages: string[][] = [];
  private readonly images: { bytes: Uint8Array; width: number; height: number }[] = [];
  private readonly used: Record<FontName, Map<number, number>> = { text: new Map(), bold: new Map() };

  constructor(
    private readonly fonts: Record<FontName, Font>,
    private readonly title: string,
  ) {}

  get count() {
    return this.pages.length;
  }
  page() {
    this.pages.push([]);
  }
  /** Writes on an earlier page: the number of the last one is known in the end. */
  on(page: number, write: () => void) {
    const rest = this.pages.splice(page + 1);
    write();
    this.pages.push(...rest);
  }
  private put(s: string) {
    this.pages.at(-1)!.push(s);
  }

  /** Can every character be written? */
  can(s: string, font: FontName = 'text') {
    return [...s].every((c) => this.fonts[font].glyph(c.codePointAt(0)!) > 0);
  }
  width(s: string, size: number, font: FontName = 'text') {
    const t = this.fonts[font];
    return ([...s].reduce((sum, c) => sum + t.advance(t.glyph(c.codePointAt(0)!)), 0) * size) / 1000;
  }
  /** `y` is the line the letters stand on. */
  text(s: string, x: number, y: number, { size = 10, font = 'text', color = '#0b1220', align = 'left' }: Style = {}) {
    const t = this.fonts[font];
    let out = '';
    for (const c of s) {
      const code = c.codePointAt(0)!;
      // A letter the font does not have is seen as missing, not as an empty place.
      const g = t.glyph(code) || t.glyph(63);
      if (!this.used[font].has(g)) this.used[font].set(g, t.glyph(code) ? code : 63);
      out += hex(g);
    }
    const left = align === 'right' ? x - this.width(s, size, font) : x;
    this.put(`BT /${font} ${f(size)} Tf ${paint(color)} rg ${f(left)} ${f(Pdf.HEIGHT - y)} Td <${out}> Tj ET`);
  }
  /** Lines that are no wider than `width`; a word that is longer alone is cut. */
  wrap(s: string, width: number, size: number, font: FontName = 'text'): string[] {
    const lines: string[] = [];
    let line = '';
    for (let word of s.split(' ')) {
      while (this.width(word, size, font) > width) {
        let n = word.length - 1;
        while (n > 1 && this.width(word.slice(0, n), size, font) > width) n--;
        if (line) lines.push(line);
        line = '';
        lines.push(word.slice(0, n));
        word = word.slice(n);
      }
      const next = line ? `${line} ${word}` : word;
      if (this.width(next, size, font) <= width) line = next;
      else {
        lines.push(line);
        line = word;
      }
    }
    return line ? [...lines, line] : lines;
  }
  private path(x: number, y: number, w: number, h: number, r: number) {
    const [l, b, k] = [x, Pdf.HEIGHT - y - h, Math.min(r, w / 2, h / 2)];
    const [e, t, c] = [l + w, b + h, k * 0.4477];
    if (!k) return `${f(l)} ${f(b)} ${f(w)} ${f(h)} re`;
    const p = (...n: number[]) => n.map(f).join(' ');
    return [
      `${p(l + k, b)} m ${p(e - k, b)} l ${p(e - c, b, e, b + c, e, b + k)} c`,
      `${p(e, t - k)} l ${p(e, t - c, e - c, t, e - k, t)} c`,
      `${p(l + k, t)} l ${p(l + c, t, l, t - c, l, t - k)} c`,
      `${p(l, b + k)} l ${p(l, b + c, l + c, b, l + k, b)} c h`,
    ].join(' ');
  }
  rect(x: number, y: number, w: number, h: number, color: string, r = 0) {
    this.put(`${paint(color)} rg ${this.path(x, y, w, h, r)} f`);
  }
  /** Points of a filled shape. */
  shape(points: readonly (readonly [number, number])[], color: string) {
    this.put(`${paint(color)} rg ${points.map(([x, y], i) => `${f(x)} ${f(Pdf.HEIGHT - y)} ${i ? 'l' : 'm'}`).join(' ')} h f`);
  }
  /** Fills the frame; what is over its edges is cut. */
  picture(bytes: Uint8Array, x: number, y: number, w: number, h: number, r = 0) {
    const size = jpegSize(bytes);
    const k = Math.max(w / size.width, h / size.height);
    const [iw, ih] = [size.width * k, size.height * k];
    this.images.push({ bytes, ...size });
    this.put(`q ${this.path(x, y, w, h, r)} W n ${f(iw)} 0 0 ${f(ih)} ${f(x - (iw - w) / 2)} ${f(Pdf.HEIGHT - y - h - (ih - h) / 2)} cm /I${this.images.length} Do Q`);
  }

  async save(made: Date): Promise<Blob> {
    const parts: Uint8Array[] = [];
    const at: number[] = [];
    let length = 0;
    const encode = new TextEncoder();
    const raw = (b: Uint8Array) => {
      parts.push(b);
      length += b.length;
    };
    const say = (s: string) => raw(encode.encode(s));
    const object = (n: number, body: () => void) => {
      at[n] = length;
      say(`${n} 0 obj\n`);
      body();
      say('\nendobj\n');
    };
    const stream = (n: number, dict: string, bytes: Uint8Array) =>
      object(n, () => {
        say(`<< ${dict} /Length ${bytes.length} >>\nstream\n`);
        raw(bytes);
        say('\nendstream');
      });
    const words = (s: string) => `<FEFF${[...Array(s.length).keys()].map((i) => hex(s.charCodeAt(i))).join('')}>`;

    raw(Uint8Array.of(0x25, 0x50, 0x44, 0x46, 0x2d, 0x31, 0x2e, 0x37, 0x0a, 0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a));
    const names: FontName[] = ['text', 'bold'];
    // 1 catalogue, 2 pages, 3 information, five objects of each font, then pictures, then two of each page.
    const images = 4 + names.length * 5;
    const pages = images + this.images.length;
    object(1, () => say('<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /DisplayDocTitle true >> >>'));
    object(2, () => say(`<< /Type /Pages /Count ${this.pages.length} /Kids [${this.pages.map((_, i) => `${pages + i * 2} 0 R`).join(' ')}] >>`));
    const date = made.toISOString().replace(/\D/g, '').slice(0, 14);
    object(3, () => say(`<< /Title ${words(this.title)} /Producer (Jafari Maps) /CreationDate (D:${date}Z) >>`));
    for (const [i, name] of names.entries()) {
      const n = 4 + i * 5;
      const font = this.fonts[name];
      const glyphs = [...this.used[name]].sort((a, b) => a[0] - b[0]);
      const base = `Inter-${name === 'bold' ? 'SemiBold' : 'Medium'}`;
      object(n, () => say(`<< /Type /Font /Subtype /Type0 /BaseFont /${base} /Encoding /Identity-H /DescendantFonts [${n + 1} 0 R] /ToUnicode ${n + 4} 0 R >>`));
      object(n + 1, () =>
        say(
          `<< /Type /Font /Subtype /CIDFontType2 /BaseFont /${base} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /CIDToGIDMap /Identity /FontDescriptor ${n + 2} 0 R /DW 600 /W [${glyphs.map(([g]) => `${g} [${font.advance(g)}]`).join(' ')}] >>`,
        ),
      );
      object(n + 2, () =>
        say(`<< /Type /FontDescriptor /FontName /${base} /Flags 32 /FontBBox [${font.box.join(' ')}] /ItalicAngle 0 /Ascent ${font.ascent} /Descent ${font.descent} /CapHeight 727 /StemV ${name === 'bold' ? 120 : 90} /FontFile2 ${n + 3} 0 R >>`),
      );
      stream(n + 3, `/Filter /FlateDecode /Length1 ${font.bytes.length}`, await deflate(font.bytes));
      const groups: string[] = [];
      for (let k = 0; k < glyphs.length; k += 100) {
        const some = glyphs.slice(k, k + 100);
        groups.push(`${some.length} beginbfchar\n${some.map(([g, c]) => `<${hex(g)}> <${[...String.fromCodePoint(c)].flatMap((x) => [...Array(x.length).keys()].map((q) => hex(x.charCodeAt(q)))).join('')}>`).join('\n')}\nendbfchar`);
      }
      stream(
        n + 4,
        '',
        encode.encode(
          `/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n${groups.join('\n')}\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend`,
        ),
      );
    }
    this.images.forEach((m, i) => stream(images + i, `/Type /XObject /Subtype /Image /Width ${m.width} /Height ${m.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode`, m.bytes));
    const resources = `<< /Font << ${names.map((x, i) => `/${x} ${4 + i * 5} 0 R`).join(' ')} >> /XObject << ${this.images.map((_, i) => `/I${i + 1} ${images + i} 0 R`).join(' ')} >> >>`;
    for (const [i, ops] of this.pages.entries()) {
      const n = pages + i * 2;
      object(n, () => say(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${Pdf.WIDTH} ${Pdf.HEIGHT}] /Resources ${resources} /Contents ${n + 1} 0 R >>`));
      stream(n + 1, '/Filter /FlateDecode', await deflate(encode.encode(ops.join('\n'))));
    }
    const start = length;
    say(`xref\n0 ${at.length}\n0000000000 65535 f \n${at.slice(1).map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')}trailer\n<< /Size ${at.length} /Root 1 0 R /Info 3 0 R >>\nstartxref\n${start}\n%%EOF\n`);
    return new Blob(parts as BlobPart[], { type: 'application/pdf' });
  }
}
