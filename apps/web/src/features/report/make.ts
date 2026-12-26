import type { JafariMap, Language, LngLat, Shot } from '@jafari/maps';
import textUrl from '../../../../../crates/mapengine/assets/Inter-Medium-subset.ttf?url';
import boldUrl from '../../../../../crates/mapengine/assets/Inter-SemiBold-subset.ttf?url';
import { className } from '../../i18n/classes';
import { isPhone } from '../../lib/media';
import { makeRoom, roomFor } from '../nano/room';
import { nanoDict } from '../../i18n/nano';
import { ApiError, reverse } from '../../lib/api';
import { getMarks, nameOf } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { formatCoords } from '../../lib/geo';
import { settings } from '../../lib/settings';
import { mapState } from '../../map/controller';
import { catalogStore } from '../layers/store';
import { eventsNear, factsOf, forecastAt, type Place, squareAround, WORLD_STATISTICS } from '../nano/facts';
import { shotsOf } from '../nano/show';
import { nano } from '../nano/store';
import { layOut } from './pages';
import { readFont } from './pdf';
import { report } from './store';

const NEARBY = ['education', 'health', 'pharmacies', 'shops', 'food', 'finance', 'transit', 'parks', 'sport', 'fuel', 'government', 'tourism'];

export const fontOf = async (url: string) => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`font: ${r.status}`);
  return readFont(new Uint8Array(await r.arrayBuffer()));
};

/** All that was asked for is drawn, or enough time has passed: aircraft never stand still. */
const settled = (map: JafariMap, most: number, signal: AbortSignal) =>
  new Promise<void>((resolve) => {
    const end = () => {
      off();
      clearTimeout(id);
      resolve();
    };
    const off = map.on('idle', end);
    const id = setTimeout(end, most);
    signal.addEventListener('abort', end, { once: true });
  });

export async function shoot(map: JafariMap, shots: Shot[], signal: AbortSignal): Promise<Uint8Array | null> {
  await map.play(shots).done;
  if (signal.aborted) return null;
  await settled(map, 7000, signal);
  if (signal.aborted) return null;
  return map.snapshot('image/jpeg', 0.88).then(async (b) => new Uint8Array(await b.arrayBuffer()), () => null);
}

/** A server that has just started or has much to do says "later": it is asked again, not left out in silence. */
export async function patiently<T>(ask: () => Promise<T>, signal: AbortSignal, tries = 6): Promise<T | null> {
  for (let i = 1; ; i++) {
    try {
      return await ask();
    } catch (e) {
      if (signal.aborted || i >= tries || !(e instanceof ApiError) || e.status !== 503) return null;
      await new Promise((r) => setTimeout(r, Math.min(3, e.retryAfter ?? 1) * 1000));
    }
  }
}

async function nearbyOf(at: LngLat, lang: Language, signal: AbortSignal) {
  // A question asked at once may be faster than the list of the layers.
  for (let i = 0; i < 20 && !catalogStore.get().catalog && !signal.aborted; i++) await new Promise((r) => setTimeout(r, 250));
  const dataset = datasets.get().current;
  const layers = (catalogStore.get().catalog?.layers ?? []).filter((l) => NEARBY.includes(l.id));
  if (!dataset || !catalogStore.get().catalog) return null;
  if (!layers.length) return [];
  const bbox = squareAround(at, 4);
  const marks = await patiently(() => getMarks({ dataset: dataset.id, layers: layers.map((l) => l.id), bbox, zoom: 14, among: 1, beside: [], q: '', lang }, signal), signal);
  return marks && layers.map((l) => ({ name: nameOf(l.names, lang, l.id), n: marks[l.id]?.total ?? 0, color: l.color ?? '#2563eb' })).sort((a, b) => b.n - a.n);
}

/** Whose data are in the report; those of the map are always there. */
function creditsOf(used: readonly string[]): string[] {
  const layers = catalogStore.get().catalog?.layers ?? [];
  const map = (datasets.get().current?.attribution ?? []).map((a) => a.text);
  const from = used.flatMap((id) => layers.filter((l) => l.source?.id === id).map((l) => l.source!.attribution || l.source!.name));
  return [...new Set([...map, ...from])].filter(Boolean);
}

/** Flies to the place, takes its pictures, gathers what is known and makes the file. */
export async function reportAbout(place: Place, signal: AbortSignal): Promise<void> {
  const { map } = mapState.get();
  if (!map) return;
  const lang = settings.get().language;
  const d = nanoDict[lang].pdf;
  const dataset = datasets.get().current;
  const country = place.class === 'country';
  report.set({ step: 'shots', url: null, file: '' });
  nano.set({ phase: 'show', stops: [{ key: `report-${place.at}`, title: place.name || formatCoords(place.at), sub: d.making, facts: [], place }], index: 0, there: true });
  // The picture has no words over it: the place is in its middle.
  makeRoom(map, {});
  try {
    const facts = factsOf(place, lang, signal);
    const rest = Promise.all([
      facts,
      forecastAt(place.at, signal),
      country ? [] : nearbyOf(place.at, lang, signal),
      country ? null : Promise.all([eventsNear(place.at, 300, 'earthquake', 30, signal), eventsNear(place.at, 50, 'fire', 1, signal), eventsNear(place.at, 500, 'volcano', 30, signal)]),
      dataset && !country ? reverse(place.at, lang, dataset.id, 1, signal).catch(() => []) : [],
      fontOf(textUrl),
      fontOf(boldUrl),
    ]);
    // A failure is met below; until then it must not be called unhandled.
    rest.catch(() => {});
    void facts.then((f) => !signal.aborted && nano.set({ stops: nano.get().stops.map((s) => ({ ...s, facts: f })) }), () => {});
    const c = map.camera();
    const all = shotsOf(place, c, false);
    const last = all.at(-1)!;
    const around = await shoot(map, [...all.slice(0, -2), { center: last.center, zoom: country ? 2.6 : Math.max(4, (last.zoom ?? 12) - 6), pitch: 0, bearing: 0, ms: 1500 }], signal);
    if (signal.aborted) return;
    const near = await shoot(map, [{ ...last, bearing: country ? 0 : -25, pitch: country ? 0 : 55, ms: 4200 }], signal);
    if (signal.aborted) return;
    if (!isPhone()) makeRoom(map, roomFor('words'), 900);
    report.set({ step: 'data' });
    const [f, forecast, nearby, risks, here, text, bold] = await rest;
    if (signal.aborted) return;
    const hit = here[0];
    const address = hit && hit.distance !== null && hit.distance < 300 ? [hit.name, hit.address].filter(Boolean).join(', ') : '';
    const name = place.name || address || formatCoords(place.at);
    const kind = place.class === 'place' || place.class === 'event' ? '' : className(place.class, lang);
    const used = [
      ...(country ? [WORLD_STATISTICS] : ['kontur-population-world-400m', 'usgs-earthquakes', 'emsc-earthquakes', 'firms-viirs-world', 'erupting-volcanoes']),
      ...(forecast?.source ? [forecast.source.id] : []),
    ];
    const pdf = layOut(
      {
        lang, name, at: place.at, made: new Date(), near, around, facts: f, forecast, nearby,
        sub: [kind, address !== name ? address : ''].filter(Boolean).join(' · '),
        risks: risks && { quakes: risks[0], fires: risks[1], volcanoes: risks[2] },
        sources: creditsOf(used),
      },
      { text, bold },
    );
    const url = URL.createObjectURL(await pdf.save(new Date()));
    const file = `Jafari-Maps-${name.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').slice(0, 60) || 'report'}.pdf`;
    if (signal.aborted) return URL.revokeObjectURL(url);
    report.set({ step: 'ready', url, file });
    nano.set({ phase: 'done', stops: nano.get().stops.map((s) => ({ ...s, title: name, sub: d.ready })) });
  } catch (e) {
    if (signal.aborted) return;
    console.error('The report was not made:', e);
    report.set({ step: 'failed' });
    nano.set({ phase: 'done' });
  }
}
