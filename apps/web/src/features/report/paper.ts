import type { Language } from '@jafari/maps';
import textUrl from '../../../../../crates/mapengine/assets/Inter-Medium-subset.ttf?url';
import boldUrl from '../../../../../crates/mapengine/assets/Inter-SemiBold-subset.ttf?url';
import { mineDict } from '../../i18n/nano-mine';
import { date } from '../../i18n/plural';
import { mapState } from '../../map/controller';
import { saveBlob } from '../nano/own-save';
import { fontOf } from './make';
import { footOf, lookOf, signOf } from './brand';
import { type Font, jpegSize, Pdf } from './pdf';

/* A report about many places: words and lists, as many pages as they need. The one about a single place is in pages.ts. */

export interface PaperRow {
  name: string;
  value: string;
  level: 'danger' | 'watch' | null;
}
export interface Paper {
  lang: Language;
  title: string;
  sub: string;
  /** JPEG of the map as it is now. */
  picture?: Uint8Array | null;
  blocks: { heading?: string; text?: string; rows?: PaperRow[]; /** A JPEG under the words. */ picture?: Uint8Array | null }[];
  sources: string[];
  limits: string;
}
const [INK, SOFT, LINE] = ['#0b1220', '#4b5667', '#dbe2ec'];
const [LEFT, RIGHT] = [36, Pdf.WIDTH - 36];
const WIDE = RIGHT - LEFT;
const BOTTOM = Pdf.HEIGHT - 48;

export function layPaper(c: Paper, fonts: { text: Font; bold: Font }, now: Date, look = lookOf()): Pdf {
  const d = mineDict[c.lang].paper;
  const pdf = new Pdf(fonts, c.title);
  let y = 0;
  const room = (h: number) => {
    if (y + h <= BOTTOM) return;
    pdf.page();
    y = 52;
  };
  const line = (s: string, size = 9.5, color = SOFT) => {
    for (const l of pdf.wrap(s, WIDE, size)) {
      room(size + 4);
      pdf.text(l, LEFT, y + size, { size, color });
      y += size + 4;
    }
  };
  pdf.page();
  const title = pdf.wrap(c.title, WIDE, 18, 'bold').slice(0, 2);
  const head = 84 + title.length * 22;
  pdf.rect(0, 0, Pdf.WIDTH, head, look.band);
  signOf(pdf, look, LEFT, 36);
  pdf.text(d.made(date(c.lang, now.getTime(), true)), RIGHT, 36, { size: 9, color: look.soft, align: 'right' });
  title.forEach((l, i) => pdf.text(l, LEFT, 68 + i * 22, { size: 18, font: 'bold', color: look.on }));
  pdf.text(pdf.wrap(c.sub, WIDE, 10)[0] ?? '', LEFT, head - 14, { size: 10, color: look.soft });
  y = head + 14;
  if (c.picture) {
    const { width, height } = jpegSize(c.picture);
    // `picture` cuts to the box: a tall map of a phone does not take a whole page.
    const h = Math.min(260, (WIDE * height) / width);
    pdf.picture(c.picture, LEFT, y, WIDE, h, 8);
    y += h + 8;
  }
  for (const b of c.blocks) {
    if (b.heading) {
      // A heading stays with its picture, not alone at the foot of a page.
      const p = b.picture && !b.text ? jpegSize(b.picture) : null;
      room(p ? Math.min(210, (WIDE * p.height) / p.width) + 50 : 56);
      y += 22;
      pdf.text(b.heading, LEFT, y, { size: 13, font: 'bold', color: INK });
      y += 12;
    }
    if (b.text) line(b.text);
    if (b.picture) {
      const { width, height } = jpegSize(b.picture);
      const h = Math.min(210, (WIDE * height) / width);
      room(h + 16);
      pdf.picture(b.picture, LEFT, y + 6, WIDE, h, 8);
      y += h + 14;
    }
    for (const r of b.rows ?? []) {
      const names = pdf.wrap(r.name, WIDE * 0.38, 9.5, 'bold').slice(0, 2);
      const values = pdf.wrap(r.value, WIDE * 0.56, 9.5);
      const h = Math.max(names.length, values.length) * 13 + 9;
      room(h);
      if (r.level) pdf.rect(LEFT, y + 6, 5, 5, r.level === 'danger' ? '#d9363e' : '#f08c3a', 2.5);
      names.forEach((l, i) => pdf.text(l, LEFT + 12, y + 12 + i * 13, { size: 9.5, font: 'bold', color: INK }));
      values.forEach((l, i) => pdf.text(l, LEFT + WIDE * 0.44, y + 12 + i * 13, { size: 9.5, color: INK }));
      y += h;
      pdf.rect(LEFT, y - 2, WIDE, 0.6, LINE);
    }
  }
  room(60);
  y += 22;
  pdf.text(d.sources, LEFT, y, { size: 11, font: 'bold', color: INK });
  y += 8;
  line(c.sources.filter(Boolean).join(' · '), 8);
  y += 6;
  line(c.limits, 8);
  const pages = pdf.count;
  for (let i = 0; i < pages; i++)
    pdf.on(i, () => {
      pdf.rect(LEFT, Pdf.HEIGHT - 36, WIDE, 0.7, LINE);
      pdf.text(footOf(look), LEFT, Pdf.HEIGHT - 22, { size: 8, font: 'bold', color: look.accent });
      pdf.text(d.page(i + 1, pages), RIGHT, Pdf.HEIGHT - 22, { size: 8, color: SOFT, align: 'right' });
    });
  return pdf;
}

/** Makes the file and gives it to the user. */
export async function savePaper(c: Paper) {
  const [text, bold, picture] = await Promise.all([
    fontOf(textUrl),
    fontOf(boldUrl),
    c.picture ?? mapState.get().map?.snapshot('image/jpeg', 0.88).then(async (b) => new Uint8Array(await b.arrayBuffer()), () => null),
  ]);
  const now = new Date();
  const pdf = layPaper({ ...c, picture }, { text, bold }, now);
  saveBlob(await pdf.save(now), `Jafari-Maps-${c.title.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').slice(0, 60)}.pdf`);
}
