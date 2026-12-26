import type { Language } from '@jafari/maps';
import textUrl from '../../../../../crates/mapengine/assets/Inter-Medium-subset.ttf?url';
import boldUrl from '../../../../../crates/mapengine/assets/Inter-SemiBold-subset.ttf?url';
import { nanoDict } from '../../i18n/nano';
import { date, num } from '../../i18n/plural';
import { datasets } from '../../lib/data';
import { type Font, Pdf } from '../report/pdf';
import { fontOf } from './day-pdf';
import { type Cell, saveBlob } from './own-save';

export interface Sheet {
  title: string;
  text: string;
  note: string;
  lang: Language;
  head: readonly string[];
  body: readonly (readonly Cell[])[];
  /** Of the columns, to each other. */
  wide: readonly number[];
  file: string;
}
const [INK, SOFT, LINE, NIGHT] = ['#0b1220', '#4b5667', '#dbe2ec', '#0b1424'];
const [LEFT, RIGHT, BOTTOM, SIZE] = [36, Pdf.WIDTH - 36, Pdf.HEIGHT - 46, 8.5];

/** A table with its words on as many pages as it takes. */
export function laySheet(s: Sheet, credits: string, fonts: { text: Font; bold: Font }, made: Date): Pdf {
  const pdf = new Pdf(fonts, s.title);
  let y = 0;
  const next = () => {
    pdf.page();
    y = 40;
  };
  const para = (text: string, size: number, color: string, font: 'text' | 'bold' = 'text') => {
    for (const l of pdf.wrap(text, RIGHT - LEFT, size, font)) {
      if (y + size + 5 > BOTTOM) next();
      y += size + 5;
      pdf.text(l, LEFT, y, { size, color, font });
    }
  };
  pdf.page();
  pdf.rect(0, 0, Pdf.WIDTH, 58, NIGHT);
  pdf.text('Jafari Maps', LEFT, 36, { size: 13, font: 'bold', color: '#f4f7fc' });
  pdf.text(nanoDict[s.lang].pdf.made(date(s.lang, made.getTime(), true)), RIGHT, 36, { size: 9, color: '#9fb0c8', align: 'right' });
  y = 70;
  para(s.title, 18, INK, 'bold');
  y += 4;
  para(s.text, 10, SOFT);
  y += 10;
  const all = s.wide.reduce((a, b) => a + b, 0);
  const unit = (RIGHT - LEFT) / all;
  const at = s.wide.map((_, i) => LEFT + s.wide.slice(0, i).reduce((a, b) => a + b, 0) * unit);
  const numeric = s.head.map((_, i) => s.body.every((r) => r[i] === null || typeof r[i] === 'number'));
  const row = (cells: readonly Cell[], head: boolean) => {
    const size = head ? 7 : SIZE;
    const lines = cells.map((c, i) => pdf.wrap(c === null ? '–' : typeof c === 'number' ? num(s.lang, c, 1) : c, s.wide[i]! * unit - 6, size, head ? 'bold' : 'text'));
    const high = Math.max(...lines.map((l) => l.length)) * (size + 2.5) + 6;
    if (y + high > BOTTOM) {
      next();
      if (!head) row(s.head, true);
    }
    lines.forEach((l, i) => l.forEach((x, k) => pdf.text(x, numeric[i] ? at[i]! + s.wide[i]! * unit - 6 : at[i]!, y + (k + 1) * (size + 2.5), { size, color: head ? SOFT : INK, font: head ? 'bold' : 'text', align: numeric[i] ? 'right' : 'left' })));
    y += high;
    pdf.rect(LEFT, y, RIGHT - LEFT, head ? 0.8 : 0.5, LINE);
  };
  row(s.head, true);
  for (const r of s.body) row(r, false);
  y += 10;
  para(s.note, 8, SOFT);
  para(credits, 8, SOFT);
  return pdf;
}

export async function savePdf(s: Sheet) {
  const [text, bold] = await Promise.all([fontOf(textUrl), fontOf(boldUrl)]);
  const credits = (datasets.get().current?.attribution ?? []).map((a) => a.text).join(' · ');
  const now = new Date();
  saveBlob(await laySheet(s, credits, { text, bold }, now).save(now), `${s.file}.pdf`);
}
