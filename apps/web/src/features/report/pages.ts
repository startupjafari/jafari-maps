import type { Language, LngLat } from '@jafari/maps';
import { nanoDict } from '../../i18n/nano';
import { date, num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import type { PointForecast } from '../../lib/catalog';
import { formatCoords, haversine } from '../../lib/geo';
import type { Happening } from '../command/model';
import { type Around, eventName, type Fact, factText, magnitude } from '../nano/facts';
import { footOf, lookOf, signOf } from './brand';
import { type Font, Pdf } from './pdf';

export interface Content {
  lang: Language;
  name: string;
  sub: string;
  at: LngLat;
  made: Date;
  /** JPEG: the place from near, and what is around it. */
  near: Uint8Array | null;
  around: Uint8Array | null;
  facts: Fact[];
  forecast: PointForecast | null;
  /** `null`: it could not be learnt; empty: nothing to tell. */
  nearby: { name: string; n: number; color: string }[] | null;
  /** `null` in each: it could not be found out. The whole is `null` for a country. */
  risks: { quakes: Around | null; fires: Around | null; volcanoes: Around | null } | null;
  sources: string[];
}

const [INK, SOFT, LINE, PALE] = ['#0b1220', '#4b5667', '#dbe2ec', '#f2f6fc'];
const [LEFT, RIGHT] = [36, Pdf.WIDTH - 36];
const WIDE = RIGHT - LEFT;
const BOTTOM = Pdf.HEIGHT - 48;

export interface Day {
  at: number;
  low: number;
  high: number;
  wind: number | null;
}
/** Days by the clock of the reader; one with less than four hours of the model tells nothing of its night or its noon. */
export function daysOf(f: PointForecast, most = 7): Day[] {
  const days = new Map<string, { at: number; t: number[]; w: number[] }>();
  for (const x of f.times) {
    const d = new Date(x.at);
    const key = `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
    const day = days.get(key) ?? { at: x.at, t: [], w: [] };
    days.set(key, day);
    if (x.values.temperature) day.t.push(x.values.temperature.value);
    if (x.values.wind) day.w.push(x.values.wind.value);
  }
  return [...days.values()]
    .filter((d) => d.t.length >= 4)
    .slice(0, most)
    .map((d) => ({ at: d.at, low: Math.min(...d.t), high: Math.max(...d.t), wind: d.w.length ? Math.max(...d.w) : null }));
}

/** Only what is known gets a place: no empty tables. */
export function layOut(c: Content, fonts: { text: Font; bold: Font }): Pdf {
  const d = nanoDict[c.lang].pdf;
  const look = lookOf();
  const pdf = new Pdf(fonts, `${c.name} — ${d.title}`);
  const n = (v: number, digits = 0) => num(c.lang, v, digits);
  let y = 0;

  const begin = () => {
    pdf.page();
    y = 52;
  };
  const room = (h: number) => {
    if (y + h > BOTTOM) begin();
  };
  const heading = (s: string, least: number) => {
    room(least + 40);
    y += 26;
    pdf.text(s, LEFT, y, { size: 13, font: 'bold' });
    y += 14;
  };
  const line = (s: string, { size = 9.5, color = SOFT, gap = 4 } = {}) => {
    for (const l of pdf.wrap(s, WIDE, size)) {
      room(size + gap);
      pdf.text(l, LEFT, y + size, { size, color });
      y += size + gap;
    }
  };

  // The head: a dark band with the mark of the map.
  pdf.page();
  pdf.rect(0, 0, Pdf.WIDTH, 118, look.band);
  const mark = (x: number, top: number, k: number) => {
    const p = ([[10, 5.5], [15, 5.5], [15, 11.96], [11, 16.6], [6.94, 11.87], [4.26, 14.13], [11, 22], [18.5, 13.24], [18.5, 2], [10, 2]] as const).map(([a, b]) => [x + a * k, top + b * k] as const);
    pdf.shape(p, '#6ca8ff');
    pdf.rect(x + 4.5 * k, top + 2 * k, 3.5 * k, 3.5 * k, '#6ca8ff', 0.7 * k);
  };
  // The sign of a company takes the place of that of the map.
  const own = !!look.name || !!look.logo;
  if (!own) mark(LEFT - 5, 20, 0.95);
  signOf(pdf, look, own ? LEFT : LEFT + 20, 36);
  pdf.text(d.made(date(c.lang, c.made.getTime(), true)), RIGHT, 36, { size: 9, color: look.soft, align: 'right' });
  let size = 24;
  while (size > 13 && pdf.width(c.name, size, 'bold') > WIDE) size--;
  pdf.text(pdf.wrap(c.name, WIDE, size, 'bold')[0] ?? '', LEFT, 76, { size, font: 'bold', color: look.on });
  pdf.text(pdf.wrap([c.sub, formatCoords(c.at)].filter(Boolean).join(' · '), WIDE, 10)[0] ?? '', LEFT, 97, { size: 10, color: look.soft });
  y = 134;

  if (c.near) {
    const h = 236;
    pdf.picture(c.near, LEFT, y, WIDE, h, 8);
    if (c.around) {
      // The surroundings stand in the corner, with a white edge.
      const [w, k] = [138, 92];
      pdf.rect(RIGHT - w - 12, y + h - k - 12, w + 4, k + 4, '#ffffff', 7);
      pdf.picture(c.around, RIGHT - w - 10, y + h - k - 10, w, k, 5);
    }
    y += h + 4;
  }

  if (c.facts.length) {
    heading(d.main, 58);
    const columns = Math.min(4, c.facts.length);
    const w = (WIDE - (columns - 1) * 10) / columns;
    c.facts.slice(0, 4).forEach((f, i) => {
      const x = LEFT + i * (w + 10);
      pdf.rect(x, y, w, 58, PALE, 7);
      let big = 17;
      while (big > 9 && pdf.width(factText(f, c.lang), big, 'bold') > w - 18) big--;
      pdf.text(factText(f, c.lang), x + 10, y + 24, { size: big, font: 'bold' });
      pdf.wrap(f.label, w - 18, 8).slice(0, 2).forEach((l, k) => pdf.text(l, x + 10, y + 38 + k * 10, { size: 8, color: SOFT }));
    });
    y += 58;
  }

  const days = c.forecast ? daysOf(c.forecast) : [];
  if (days.length > 1) {
    heading(d.weather, 96);
    const w = WIDE / days.length;
    const [low, high] = [Math.min(...days.map((x) => x.low)), Math.max(...days.map((x) => x.high))];
    const top = (v: number) => y + 38 + (high === low ? 0 : ((high - v) / (high - low)) * 34);
    const wind = c.forecast!.fields.find((f) => f.id === 'wind')?.unit ?? 'm/s';
    days.forEach((x, i) => {
      const mid = LEFT + i * w + w / 2;
      const centre = (s: string, at: number, o: { size: number; color?: string; font?: 'bold' }) => pdf.text(s, mid - pdf.width(s, o.size, o.font) / 2, at, o);
      const day = new Date(x.at);
      centre(`${String(day.getDate()).padStart(2, '0')}.${String(day.getMonth() + 1).padStart(2, '0')}`, y + 10, { size: 9, color: SOFT });
      const [a, b] = [top(x.high), Math.max(top(x.low), top(x.high) + 5)];
      pdf.rect(mid - 3, a, 6, b - a, x.high > 0 ? '#f08c3a' : '#5b8def', 3);
      centre(`${n(x.high)}°`, a - 5, { size: 9.5, font: 'bold' });
      centre(`${n(x.low)}°`, b + 12, { size: 9, color: SOFT });
    });
    y += 90;
    const most = Math.max(...days.map((x) => x.wind ?? 0));
    if (most) line(`${d.wind} ${n(most, 1)} ${unitName(wind, c.lang)}`);
  }

  const near = c.nearby?.filter((x) => x.n > 0) ?? [];
  if (near.length) {
    heading(d.nearby, 60);
    const most = Math.max(...near.map((x) => x.n));
    const w = (WIDE - 24) / 2;
    near.forEach((x, i) => {
      if (i % 2 === 0) room(22);
      const at = LEFT + (i % 2) * (w + 24);
      const label = pdf.wrap(x.name, w - 40, 9)[0] ?? '';
      pdf.text(label, at, y + 9, { size: 9 });
      pdf.text(n(x.n), at + w, y + 9, { size: 9, font: 'bold', align: 'right' });
      pdf.rect(at, y + 13, w, 3, LINE, 1.5);
      pdf.rect(at, y + 13, Math.max(3, (w * x.n) / most), 3, x.color, 1.5);
      if (i % 2 || i === near.length - 1) y += 24;
    });
  }

  if (!c.nearby) {
    heading(d.nearby, 20);
    line(d.unknown);
  }

  if (c.risks) {
    const { quakes, fires, volcanoes } = c.risks;
    heading(d.risks, 60);
    const amount = (a: Around) => (a.more ? d.atLeast(n(a.list.length)) : n(a.list.length));
    if (quakes) line(quakes.list.length ? d.quakes(amount(quakes)) : d.noQuakes, { color: INK });
    for (const e of quakes?.list.slice(0, 5) ?? []) event(e);
    if (fires) line(fires.list.length ? d.fires(amount(fires)) : d.noFires, { color: INK });
    if (volcanoes?.list.length) {
      line(d.volcanoes(amount(volcanoes)), { color: INK });
      for (const e of volcanoes.list.slice(0, 3)) event(e);
    }
    if (!quakes && !fires && !volcanoes) line(d.unknown);
  }
  function event(e: Happening) {
    room(16);
    pdf.rect(LEFT, y + 4, 4, 4, e.level === 'critical' ? '#d9363e' : e.level === 'warning' ? '#f08c3a' : '#8995a8', 2);
    const far = `${n(haversine(c.at, e.position) / 1000)}\u00A0${unitName('km', c.lang)}`;
    const name = eventName(e, c.lang);
    const what = [magnitude(e, c.lang), pdf.can(name) ? name : '', date(c.lang, e.at)].filter(Boolean).join(' · ');
    pdf.text(pdf.wrap(what, WIDE - 80, 9)[0] ?? '', LEFT + 11, y + 9.5, { size: 9, color: SOFT });
    pdf.text(far, RIGHT, y + 9.5, { size: 9, color: SOFT, align: 'right' });
    y += 15;
  }

  heading(d.sources, 40);
  line(c.sources.join(' · '), { size: 8, gap: 3 });
  y += 6;
  line(d.limits, { size: 8, gap: 3 });

  const pages = pdf.count;
  for (let i = 0; i < pages; i++)
    pdf.on(i, () => {
      pdf.rect(LEFT, Pdf.HEIGHT - 36, WIDE, 0.7, LINE);
      pdf.text(footOf(look), LEFT, Pdf.HEIGHT - 22, { size: 8, font: 'bold', color: look.accent });
      pdf.text(d.page(i + 1, pages), RIGHT, Pdf.HEIGHT - 22, { size: 8, color: SOFT, align: 'right' });
    });
  return pdf;
}
