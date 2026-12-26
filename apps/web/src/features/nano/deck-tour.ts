import type { Language, LngLat } from '@jafari/maps';
import { className } from '../../i18n/classes';
import { deckDict } from '../../i18n/nano-deck';
import { num } from '../../i18n/plural';
import { getFeature, type FeatureCard } from '../../lib/api';
import { getMarks } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { haversine } from '../../lib/geo';
import { squareAround, type Place } from './facts';
import { farOf } from './mine-words';
import { askedAloud, canSpeak, wake } from './voice-speak';
import type { Chapter, Doing } from './turns';

const STOPS = 7;
/** Cards are asked for one by one: this is all a tour may cost the server. */
const ASKED = 48;
const APART = 180;

export interface Sight {
  name: string;
  at: LngLat;
  class: string;
  height: number | null;
  floors: number | null;
  address: string | null;
  worth: number;
}
const count = (v: string | undefined) => (v && /^\d+(?:\.\d+)?(?: ?m)?$/.test(v) ? Number.parseFloat(v) : null);
/** The map knows neither the year nor the architect: a stop is worth what its own card tells. */
export function sightOf(card: Pick<FeatureCard, 'name' | 'names' | 'position' | 'class' | 'attrs' | 'address'>): Sight | null {
  const { attrs: a, name } = card;
  if (!name || name.startsWith('(')) return null;
  const [height, floors] = [count(a.height), count(a['building:levels'])];
  const has = (...keys: string[]) => (keys.some((k) => a[k]) ? 1 : 0);
  const worth =
    (a.wikidata ? 2 : 0) + has('website', 'contact:website') + has('opening_hours') + has('int_name', 'official_name', 'alt_name') + (height !== null ? 1 : 0) +
    (['museum', 'theatre', 'monument'].includes(card.class) || /^historic=/.test(a.kind ?? '') ? 1 : 0) + (Object.keys(card.names).length > 2 ? 1 : 0);
  // An animal of a zoo has an entry in an encyclopedia and nothing else.
  return worth < 3 ? null : { name, at: card.position, class: card.class, height, floors, address: a['addr:street'] ? [a['addr:street'], a['addr:housenumber']].filter(Boolean).join(', ') : null, worth };
}
/** The best ones, not two in one yard, then from the one nearest to the middle always to the nearest that is left. */
export function wayThrough(sights: readonly Sight[], from: LngLat, most = STOPS): Sight[] {
  const best: Sight[] = [];
  for (const s of [...sights].sort((a, b) => b.worth - a.worth || haversine(a.at, from) - haversine(b.at, from))) {
    if (best.length === most) break;
    if (best.every((x) => haversine(x.at, s.at) > APART && x.name.toLowerCase() !== s.name.toLowerCase())) best.push(s);
  }
  const out: Sight[] = [];
  let at = from;
  while (best.length) {
    const i = best.reduce((m, s, n) => (haversine(s.at, at) < haversine(best[m]!.at, at) ? n : m), 0);
    out.push(...best.splice(i, 1));
    at = out.at(-1)!.at;
  }
  return out;
}

async function sightsOf(place: Place, d: Doing): Promise<Sight[]> {
  const dataset = datasets.get().current;
  if (!dataset) return [];
  const known = new Set<string>();
  const all: { id: string; at: LngLat; order: number }[] = [];
  // The middle first: its streets are walked, the outskirts are driven.
  for (const km of [3, 9]) {
    const marks = await getMarks({ dataset: dataset.id, layers: ['tourism:attraction+museum+historic+theatre+monument'], bbox: squareAround(place.at, km), zoom: 17, among: 1, beside: [], q: '', lang: d.lang }, d.signal);
    for (const l of Object.values(marks))
      for (const m of l.marks) {
        if (!m.id || !m.name || known.has(m.id)) continue;
        known.add(m.id);
        all.push({ id: m.id, at: m.at, order: (m.category === 'museum' || m.category === 'historic' ? 0 : m.category === 'monument' ? 2500 : 1000) + haversine(m.at, place.at) });
      }
    if (all.length >= ASKED) break;
  }
  const some = all.sort((a, b) => a.order - b.order).slice(0, ASKED);
  const out: Sight[] = [];
  for (let i = 0; i < some.length && !d.signal.aborted; i += 6)
    out.push(...(await Promise.all(some.slice(i, i + 6).map((s) => getFeature(dataset.id, s.id, d.lang, s.at, d.signal).then(sightOf, () => null)))).filter((s) => s !== null));
  return out;
}

const saidOf = (s: Sight, before: Sight | null, lang: Language) => {
  const w = deckDict[lang].tour;
  return [
    before ? w.next(farOf(lang, haversine(before.at, s.at) / 1000)) : w.first,
    s.height !== null && w.height(num(lang, s.height, 1)), s.floors !== null && s.floors > 1 && w.floors(num(lang, s.floors)), s.address && w.address(s.address),
  ].filter(Boolean).join(' ');
};

export async function guide(place: Place, d: Doing): Promise<void> {
  const { lang } = d;
  const w = deckDict[lang].tour;
  // The words that ask for a guide are a press, and only after one a page may sound.
  if (canSpeak(lang)) {
    askedAloud(d.text);
    wake();
  }
  // The planet turns meanwhile, or the town is flown to.
  const way = wayThrough(await sightsOf(place, d), place.at);
  if (d.signal.aborted) return;
  if (way.length < 3) return d.answer({ title: w.none, text: w.noneText(place.name) });
  const long = way.reduce((sum, s, i) => sum + (i ? haversine(way[i - 1]!.at, s.at) : 0), 0) / 1000;
  const note = '© OpenStreetMap';
  const chapters: Chapter[] = [
    { place: { ...place, class: 'city' }, title: place.name, sub: w.kind, say: [w.begin(way.length, farOf(lang, long)), !canSpeak(lang) && w.mute].filter(Boolean).join(' '), facts: [], note },
    ...way.map((s, i): Chapter => ({ place: { name: s.name, at: s.at, class: 'place', bounds: null, land: null, facts: [] }, title: s.name, sub: `${i + 1} / ${way.length} · ${className(s.class, lang)}`, say: saidOf(s, way[i - 1] ?? null, lang), facts: [], note, look: { zoom: 17, bearing: (i * 70) % 360 } })),
    { place: { ...place, class: 'city' }, title: place.name, sub: w.kind, say: w.end(way.length), facts: [], note },
  ];
  await d.story(Promise.resolve(chapters));
}
