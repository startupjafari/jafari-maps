import type { Language, LngLat } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import textUrl from '../../../../../crates/mapengine/assets/Inter-Medium-subset.ttf?url';
import boldUrl from '../../../../../crates/mapengine/assets/Inter-SemiBold-subset.ttf?url';
import { t } from '../../i18n';
import { nanoDict } from '../../i18n/nano';
import { dayDict } from '../../i18n/nano-day';
import { date, num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { datasets } from '../../lib/data';
import { mapArea, mapState } from '../../map/controller';
import { lookOf, signOf } from '../report/brand';
import { type Font, Pdf, readFont } from '../report/pdf';
import { clockAt, nights } from './day-plan';
import { fileName, frameOf, type Round } from './day-run';
import { taken } from './room';

export interface Told {
  title: string;
  text: string;
  note: string;
  lang: Language;
}
/** The map with the way on it, and where on the picture the stops are, 0..1. */
export interface Shown {
  jpeg: Uint8Array;
  ratio: number;
  marks: { x: number; y: number; text: string }[];
}

const [INK, SOFT, LINE] = ['#0b1220', '#4b5667', '#dbe2ec'];
const [LEFT, RIGHT] = [36, Pdf.WIDTH - 36];
const WIDE = RIGHT - LEFT;
const BOTTOM = Pdf.HEIGHT - 46;

export function layRound(r: Round, told: Told, shown: Shown | null, credits: string, fonts: { text: Font; bold: Font }, made: Date): Pdf {
  const { lang } = told;
  const w = dayDict[lang];
  const look = lookOf();
  const f = makeFormat(lang, t().units);
  const pdf = new Pdf(fonts, told.title);
  let y = 0;
  const para = (s: string, size: number, color = INK, font: 'text' | 'bold' = 'text') => {
    for (const l of pdf.wrap(s, WIDE, size, font)) {
      if (y + size + 5 > BOTTOM) next();
      y += size + 5;
      pdf.text(l, LEFT, y, { size, color, font });
    }
  };
  const next = () => {
    pdf.page();
    y = 40;
  };
  pdf.page();
  pdf.rect(0, 0, Pdf.WIDTH, 58, look.band);
  signOf(pdf, look, LEFT, 36, 13);
  pdf.text(nanoDict[lang].pdf.made(date(lang, made.getTime(), true)), RIGHT, 36, { size: 9, color: look.soft, align: 'right' });
  y = 70;
  para(told.title, 18, INK, 'bold');
  y += 4;
  para(told.text, 10, SOFT);
  y += 14;
  if (shown) {
    const h = Math.min(300, WIDE / shown.ratio);
    const wide = h * shown.ratio;
    const x = LEFT + (WIDE - wide) / 2;
    pdf.picture(shown.jpeg, x, y, wide, h, 8);
    for (const m of [...shown.marks].reverse()) {
      const [cx, cy] = [x + m.x * wide, y + m.y * h];
      pdf.rect(cx - 8.5, cy - 8.5, 17, 17, '#ffffff', 8.5);
      pdf.rect(cx - 7, cy - 7, 14, 14, look.accent, 7);
      pdf.text(m.text, cx - pdf.width(m.text, 8, 'bold') / 2, cy + 3, { size: 8, font: 'bold', color: '#ffffff' });
    }
    y += h + 16;
  }

  const clock = (at: number) => {
    const n = nights(r.from, at, r.zone);
    return n ? w.nextDay(clockAt(at, r.zone), n) : clockAt(at, r.zone);
  };
  const [num0, name, arrive, leave, , , sky] = w.sheet as [string, string, string, string, string, string, string];
  const at = { n: LEFT, name: LEFT + 22, arrive: LEFT + 290, leave: LEFT + 350, km: LEFT + 415, min: LEFT + 475, sky: RIGHT };
  const head = () => {
    y += 12;
    const o = { size: 7.5, color: SOFT } as const;
    pdf.text(num0, at.n, y, o);
    pdf.text(name, at.name, y, o);
    for (const [s, x] of [[arrive, at.arrive], [leave, at.leave], [f.distance(1e5).replace(/^[\d\s\u00A0]+/, ''), at.km], [f.duration(60).replace(/^[\d\s\u00A0]+/, ''), at.min], [sky, at.sky]] as const) pdf.text(s, x, y, { ...o, align: 'right' });
    y += 5;
    pdf.rect(LEFT, y, WIDE, 0.8, LINE);
  };
  head();
  const row = (cells: { n: string; name: string; arrive?: string; leave?: string; km?: string; min?: string; sky?: string }) => {
    const lines = pdf.wrap(cells.name, 200, 9.5);
    if (y + lines.length * 12 + 10 > BOTTOM) {
      next();
      head();
    }
    y += 14;
    pdf.text(cells.n, at.n, y, { size: 9.5, font: 'bold', color: look.accent });
    for (const k of ['arrive', 'leave', 'km', 'min', 'sky'] as const) if (cells[k]) pdf.text(cells[k], at[k], y, { size: 9.5, align: 'right' });
    lines.forEach((l, i) => pdf.text(l, at.name, y + i * 12, { size: 9.5, font: 'bold' }));
    y += (lines.length - 1) * 12 + 6;
    pdf.rect(LEFT, y, WIDE, 0.5, LINE);
  };
  const leg = (l: { distance: number; duration: number } | null) => (l ? { km: num(lang, l.distance / 1000, 1), min: num(lang, Math.ceil(l.duration / 60)) } : {});
  r.rows.forEach((x, i) => row({ n: String(i + 1), name: x.point.name, arrive: clock(x.arrive), leave: clock(x.leave), ...leg(x.leg), ...(x.weather && { sky: `${num(lang, x.weather.temperature)}°` }) }));
  if (r.home) row({ n: String(r.rows.length + 1), name: `${r.rows[0]!.point.name} (${w.back})`, arrive: clock(r.home.at), ...leg(r.home.leg) });
  r.later.forEach((p) => row({ n: '–', name: `${p.name} (${w.later})` }));
  y += 12;
  para(told.note, 8, SOFT);
  para(credits, 8, SOFT);
  return pdf;
}

export const fontOf = async (url: string) => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`font: ${r.status}`);
  return readFont(new Uint8Array(await r.arrayBuffer()));
};

/** The free part of the map, without what the words cover. */
async function shoot(r: Round): Promise<Shown | null> {
  const { map } = mapState.get();
  const whole = frameOf([...r.line, ...r.later.map((p) => p.at)]);
  if (!map || !whole) return null;
  await map.play([{ ...whole, ms: 600 }]).done;
  await new Promise<void>((ok) => {
    const off = map.on('idle', () => (off(), ok()));
    setTimeout(() => (off(), ok()), 5000);
  });
  const picture = await map.snapshot('image/png').then(createImageBitmap, () => null);
  if (!picture) return null;
  const { width, height } = mapArea();
  const k = picture.width / width;
  const [w, h] = [width - taken.left, height - taken.bottom];
  const canvas = new OffscreenCanvas(Math.round(w * k), Math.round(h * k));
  canvas.getContext('2d')!.drawImage(picture, -taken.left * k, 0);
  picture.close();
  const jpeg = new Uint8Array(await (await canvas.convertToBlob({ type: 'image/jpeg', quality: 0.88 })).arrayBuffer());
  const place = (p: LngLat) => map.project(p) as [number, number];
  const marks = r.rows.map((x, i) => {
    const [px, py] = place(x.point.at);
    return { x: (px - taken.left) / w, y: py / h, text: String(i + 1) };
  });
  return { jpeg, ratio: w / h, marks: marks.filter((m) => m.x > 0 && m.x < 1 && m.y > 0 && m.y < 1) };
}

export async function dayPdf(r: Round, told: Told) {
  const w = dayDict[told.lang];
  toast(w.making);
  const [shown, text, bold] = await Promise.all([shoot(r).catch(() => null), fontOf(textUrl), fontOf(boldUrl)]);
  const credits = (datasets.get().current?.attribution ?? []).map((a) => a.text).join(' · ');
  const now = new Date();
  const url = URL.createObjectURL(await layRound(r, told, shown, credits, { text, bold }, now).save(now));
  const a = document.createElement('a');
  a.href = url;
  a.download = `${fileName(r, w.file)}.pdf`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
  toast(w.ready);
}
