import { Download, MonitorPlay } from 'lucide-react';
import type { LngLat } from '@jafari/maps';
import { deckDict } from '../../i18n/nano-deck';
import { briefDict } from '../../i18n/nano-brief';
import { mineDict } from '../../i18n/nano-mine';
import { date, num } from '../../i18n/plural';
import { datasets } from '../../lib/data';
import { session } from '../../lib/session';
import { formatCoords, boundsOf, zoomFor } from '../../lib/geo';
import { mapArea } from '../../map/controller';
import { toast } from '@jafari/maps-ui';
import type { Slide } from '../report/pptx';
import type { DeckAsk } from './deck-words';
import { factText, find, peopleIn, type Place } from './facts';
import { hitWords, skyWords, sourceNote } from './mine';
import { threats, type Threat } from './mine-check';
import { ofTable, saved } from './mine-objects';
import { calculate, say as valueText } from './own';
import { saveBlob } from './own-save';
import { own } from './own-store';
import { measures, nameOf } from './own-table';
import { makeRoom, roomFor } from './room';
import { dressScene, shotsOf } from './show';
import { nano } from './store';
import type { Chapter, Doing } from './turns';

export async function carryDeck(ask: DeckAsk, d: Doing): Promise<void> {
  const w = deckDict[d.lang];
  switch (ask.do) {
    case 'slides':
      return ask.file ? tableSlides(d) : storySlides(ask.about, d);
    case 'branches':
      return branches(d);
    case 'chart':
      return (await import('./deck-chart')).chart(ask.rest, d);
    case 'then':
      return ask.place ? (await import('./deck-chart')).thenNow(ask.place, d) : d.fail();
    case 'tour': {
      const place = await find(ask.place, d.lang, null, d.signal);
      if (d.signal.aborted) return;
      if (!place || place.wide || place.class === 'country') return d.answer({ title: w.tour.none, text: w.tour.noneText(place?.name ?? ask.place) });
      return (await import('./deck-tour')).guide(place, d);
    }
    case 'mail': {
      const { BriefOrder } = await import('./DeckViews');
      return d.answer({ title: briefDict[d.lang].every, text: session.get().user ? '' : briefDict[d.lang].mailGuest, view: BriefOrder });
    }
    case 'showcase': {
      const { openShowcase } = await import('./showcase');
      d.answer({ title: w.showcase.start, text: w.showcase.text, actions: [{ label: w.showcase.start, icon: MonitorPlay, run: openShowcase }] });
      return openShowcase();
    }
    case 'script': {
      const { loadScript, playScript } = await import('./script');
      if (ask.play && loadScript()) return playScript(loadScript(), d);
      const { ScriptView } = await import('./DeckViews');
      return d.answer({ title: w.script.title, text: w.script.text, view: ScriptView });
    }
    case 'brand': {
      const { BrandView } = await import('./DeckViews');
      return d.answer({ title: w.brand.title, text: w.brand.text, view: BrandView });
    }
    case 'widget': {
      const { WidgetView } = await import('./DeckViews');
      return d.answer({ title: w.widget.title, text: w.widget.text, view: WidgetView });
    }
  }
}

/** Of a file or a story: each one is a flight and a picture. */
const MOST_SLIDES = 12;
/** What is being done is told where a show tells its places, and "stop" stops it. */
function working(title: string, sub: string) {
  nano.set({ phase: 'show', stops: [{ key: 'deck', title, sub, facts: [], place: null }], index: 0, there: true });
}
/** A picture has no room for words. */
async function pictured<T>(d: Doing, work: (shoot: (place: Place | null, all?: readonly LngLat[]) => Promise<Uint8Array | null>) => Promise<T>): Promise<T> {
  const { shoot } = await import('../report/make');
  const { map, signal } = d;
  makeRoom(map, {});
  try {
    return await work((place, all) => {
      const box = all?.length ? boundsOf(all) : null;
      if (box) {
        const { width, height } = mapArea();
        return shoot(map, [{ center: [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2], zoom: Math.max(1, Math.min(14, zoomFor(box, width * 0.8, height * 0.7))), pitch: 0, bearing: 0, ms: 1600 }], signal);
      }
      if (!place) return shoot(map, [{ center: map.camera().center, zoom: 1.4, pitch: 0, bearing: 0, ms: 1600 }], signal);
      const last = shotsOf(place, map.camera(), place.class === 'region').at(-1)!;
      return shoot(map, [{ ...last, bearing: place.class === 'place' ? 0 : last.bearing, pitch: Math.min(50, last.pitch ?? 0), ms: 1800 }], signal);
    });
  } finally {
    if (!signal.aborted) makeRoom(map, roomFor('words'), 600);
  }
}

async function handOver(title: string, sub: string, slides: Slide[], sources: string[], d: Doing, mine: boolean) {
  const w = deckDict[d.lang].slides;
  const { makePptx, PPTX } = await import('../report/pptx');
  const now = new Date();
  const list = [...new Set(['© OpenStreetMap', ...sources])].filter(Boolean);
  const bytes = makePptx({ lang: d.lang, title, sub, slides, sources: { title: w.sources, list } }, { date: now, text: w.made(date(d.lang, now.getTime())) });
  const give = () => saveBlob(new Blob([bytes as BlobPart], { type: PPTX }), `Jafari-Maps-${title.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').slice(0, 60) || 'deck'}.pptx`);
  give();
  // The opening and the sources are slides as well.
  d.answer({ title: w.ready, text: w.text(slides.length + 2), rows: slides.map((s, i) => ({ name: s.title, value: String(i + 2) })), ...(mine && { own: true }), actions: [{ label: w.again, icon: Download, run: give }] });
}

/** The chapters of a story with their pictures: what is said over the map is written on the slides. */
async function storySlides(about: string | null, d: Doing) {
  const w = deckDict[d.lang].slides;
  if (!about) return d.answer({ title: w.about, text: w.aboutText });
  const { nameStory } = await import('./story');
  let chapters: Chapter[] = [];
  let told = false;
  working(about, w.making(1, MOST_SLIDES));
  await nameStory(about, true, { ...d, story: async (load) => { chapters = await load; }, run: async () => { told = true; } });
  if (d.signal.aborted) return;
  if (told || !chapters.length) return d.answer({ title: w.none, text: w.noneText });
  const some = chapters.slice(0, MOST_SLIDES);
  const slides = await pictured(d, async (shoot) => {
    const out: Slide[] = [];
    for (const [i, c] of some.entries()) {
      working(c.title, w.making(i + 1, some.length));
      dressScene(c.topic ?? null);
      const picture = await shoot(c.far ? null : c.place);
      if (d.signal.aborted) break;
      out.push({ title: c.title, sub: c.sub, text: c.say, facts: c.facts.slice(0, 6).map((f) => ({ label: f.label, value: factText(f, d.lang) })), picture, note: c.note });
    }
    return out;
  });
  dressScene(null);
  if (d.signal.aborted) return;
  const map = (datasets.get().current?.attribution ?? []).map((a) => a.text);
  await handOver(some[0]!.title, w.sub, slides, [...map, ...some.flatMap((c) => c.note ?? [])], d, false);
}

/** Of the open file: all of it, its greatest rows, and a picture of the first of them. */
async function tableSlides(d: Doing) {
  const { lang } = d;
  const w = deckDict[lang].slides;
  const { table: t, spots, name, value } = own.get();
  if (!t) return d.answer({ title: w.about, text: w.aboutText });
  const title = name.replace(/\.[^.]*$/, '');
  const main = value ?? measures(t).find((c) => !t.columns[c]!.plain) ?? null;
  const col = main === null ? null : t.columns[main]!;
  const rows = t.cells.map((_, i) => i);
  const order = main === null ? rows : rows.filter((i) => t.values[i]![main] !== null).sort((a, b) => t.values[b]![main]! - t.values[a]![main]!);
  const values = main === null ? [] : order.map((i) => t.values[i]![main]!);
  const at = spots.flatMap((s) => (s ? [s.at] : []));
  const few = order.filter((i) => spots[i]).slice(0, 6);
  const slides = await pictured(d, async (shoot) => {
    working(title, w.making(1, few.length + 1));
    const out: Slide[] = [
      {
        title: w.all, sub: name, picture: at.length ? await shoot(null, at) : null,
        facts: [
          { label: w.rows, value: num(lang, rows.length) }, { label: w.placed, value: num(lang, at.length) },
          ...(col && values.length ? [...(col.kind === 'percent' ? [] : [{ label: w.sum(col.label), value: valueText(col, calculate('sum', values), lang) }]), { label: w.avg(col.label), value: valueText(col, calculate('avg', values), lang, Math.max(1, col.digits)) }] : []),
        ],
      },
    ];
    if (col && order.length > 1) out.push({ title: w.top(col.label), sub: name, bars: order.slice(0, 10).map((i) => ({ name: nameOf(t, i), value: t.values[i]![main!]!, text: valueText(col, t.values[i]![main!]!, lang) })) });
    for (const [n, i] of few.entries()) {
      if (d.signal.aborted) break;
      working(nameOf(t, i), w.making(n + 2, few.length + 1));
      out.push({
        title: nameOf(t, i), sub: name, picture: await shoot({ name: nameOf(t, i), at: spots[i]!.at, class: 'place', bounds: null, land: null }),
        facts: t.columns.flatMap((c, k) => (t.cells[i]![k] === null || t.cells[i]![k] === '' || ['lat', 'lon', 'pair', 'name'].includes(c.role ?? '') ? [] : [{ label: c.label, value: String(c.kind === 'text' ? t.cells[i]![k] : valueText(c, t.values[i]![k]!, lang)) }])).slice(0, 7),
      });
    }
    if (order.length) out.push({ title: w.data, sub: name, rows: order.slice(0, 60).map((i) => ({ name: nameOf(t, i), value: col ? valueText(col, t.values[i]![main!]!, lang) : '' })) });
    return out;
  });
  if (!d.signal.aborted) await handOver(title, w.own, slides, [name], d, true);
}

const MOST_PICTURES = 12;
const MOST_BRANCHES = 60;
const AROUND_KM = 5;
/** One file about all places of the user: those in danger come first. */
async function branches(d: Doing) {
  const { lang, signal } = d;
  const w = deckDict[lang].branches;
  const o = ofTable() ?? (await saved('places'));
  if (signal.aborted) return;
  if (!o.list.length) return d.answer({ title: w.need, text: w.needText });
  working(w.title(o.list.length), w.making(0, Math.min(o.list.length, MOST_BRANCHES)));
  const t = await threats(o, lang, signal);
  if (signal.aborted) return;
  const of = new Map<number, Threat[]>();
  for (const x of t.list) of.set(x.object, [...(of.get(x.object) ?? []), x]);
  const weight = (i: number) => (of.get(i) ?? []).reduce((m, x) => Math.max(m, x.rank === 'danger' ? 2 : 1), 0);
  const order = o.list.map((_, i) => i).sort((a, b) => weight(b) - weight(a) || a - b).slice(0, MOST_BRANCHES);
  const { table, name: file } = own.get();
  const cells = o.from === 'file' ? table : null;
  const people = new Map<number, number>();
  for (let i = 0; i < order.length && !signal.aborted; i += 6)
    await Promise.all(order.slice(i, i + 6).map((n) => peopleIn(o.list[n]!.at, AROUND_KM * 2, signal).then((v) => v !== null && people.set(n, v), () => {})));
  const mine = mineDict[lang].one;
  const words = (i: number) => (of.get(i) ?? []).map((x) => (x.of === 'weather' ? skyWords(x.weather!, lang) : `${mine[x.of]}: ${hitWords(x.of, x.hit!, lang)}`));
  const [picture, blocks] = await pictured(d, async (shoot) => {
    const whole = await shoot(null, o.list.map((m) => m.at));
    const out = [];
    for (const [n, i] of order.entries()) {
      if (signal.aborted) break;
      const m = o.list[i]!;
      working(m.name, w.making(n + 1, order.length));
      const sky = t.outlooks[i];
      const danger = words(i);
      const level = weight(i) === 2 ? ('danger' as const) : weight(i) === 1 ? ('watch' as const) : null;
      const row = (name: string, value: string) => ({ name, value, level: null });
      out.push({
        heading: m.name,
        rows: [
          row(w.coords, formatCoords(m.at)),
          ...(m.rough ? [row(w.rough, '')] : []),
          ...(cells && m.row !== undefined ? cells.columns.flatMap((c, k) => (['lat', 'lon', 'pair', 'name'].includes(c.role ?? '') || cells.cells[m.row!]![k] == null || cells.cells[m.row!]![k] === '' ? [] : [row(c.label, String(c.kind === 'text' ? cells.cells[m.row!]![k] : valueText(c, cells.values[m.row!]![k]!, lang)))])).slice(0, 6) : []),
          ...(people.has(i) ? [row(w.people(AROUND_KM), num(lang, Math.round(people.get(i)!)))] : []),
          row(w.weather, sky ? w.line(num(lang, sky.min), num(lang, sky.max), num(lang, sky.gusts), num(lang, sky.rain, 1)) : w.noWeather),
          ...(danger.length ? danger.map((x) => ({ name: w.near, value: x, level })) : [row(w.near, w.calm)]),
        ],
        picture: n < MOST_PICTURES ? await shoot({ name: m.name, at: m.at, class: 'place', bounds: null, land: null }) : null,
      });
    }
    return [whole, out] as const;
  });
  if (signal.aborted) return;
  const sub = o.from === 'file' ? file : date(lang, Date.now());
  const worst = order.filter((i) => weight(i) > 0);
  const { savePaper } = await import('../report/paper');
  const paper = {
    lang, title: w.title(o.list.length), sub, picture, sources: [sourceNote(t.checked, lang, !!t.weather), '© OpenStreetMap', 'Kontur Population, CC BY 4.0'].filter(Boolean),
    blocks: [
      ...(worst.length ? [{ heading: w.worst, rows: worst.map((i) => ({ name: o.list[i]!.name, value: words(i)[0] ?? '', level: weight(i) === 2 ? ('danger' as const) : ('watch' as const) })) }] : [{ text: w.calm }]),
      ...blocks, ...(o.list.length > order.length ? [{ text: w.more(o.list.length - order.length) }] : []),
    ],
    limits: w.limits,
  };
  await savePaper(paper);
  if (signal.aborted) return;
  const again = () => void savePaper(paper).catch(() => toast(deckDict[lang].slides.none, { tone: 'error' }));
  d.answer({
    title: w.ready, text: w.text(order.length, blocks.filter((b) => b.picture).length), own: true,
    rows: order.map((i) => ({ name: o.list[i]!.name, value: words(i)[0] ?? w.calm, place: { name: o.list[i]!.name, at: o.list[i]!.at, class: 'place', bounds: null, land: null } })),
    actions: [{ label: deckDict[lang].slides.again, icon: Download, run: again }],
  });
}
