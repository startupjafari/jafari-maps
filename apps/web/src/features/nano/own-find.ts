import type { Language, LngLat } from '@jafari/maps';
import { ApiError, type Hit, isAbort, isPartial, search } from '../../lib/api';
import { haversine } from '../../lib/geo';
import { roleOf, type Table } from './own-table';
import { forms } from './plan';

/** `sure`: this address; `rough`: only its street or town was found; `none`: nothing alike. */
export interface Found {
  sure: 'sure' | 'rough' | 'none';
  at: LngLat | null;
  /** What the map calls it. */
  as: string;
}
export interface Address {
  address: string;
  city: string;
  country: string;
}
export const AT_ONCE = 4;
export const AT_MOST = 500;
/** The server lets 300 searches a minute through, and the map itself needs some: a quick start, then an even step. */
export const PACE = { burst: 40, ms: 260 };
const NONE: Found = { sure: 'none', at: null, as: '' };

const LETTERS: Record<string, string> = {
  а: 'a', ә: 'a', б: 'b', в: 'v', г: 'g', ғ: 'g', д: 'd', е: 'e', ё: 'e', ж: 'zh', з: 'z', и: 'i', й: 'i', і: 'i', к: 'k', қ: 'k', л: 'l', м: 'm', н: 'n', ң: 'n', о: 'o', ө: 'o', п: 'p', р: 'r', с: 's', т: 't', у: 'u', ұ: 'u', ү: 'u',
  ф: 'f', х: 'h', һ: 'h', ц: 'ts', ч: 'ch', ш: 'sh', щ: 'sh', ъ: '', ы: 'y', ь: '', э: 'e', ю: 'iu', я: 'ia',
};
/** The same letters for a name in Russian, Kazakh and English. */
export const fold = (s: string) => [...s.toLowerCase()].map((c) => LETTERS[c] ?? c).join('').normalize('NFD').replace(/[\u0300-\u036f]/g, '');
/** Words of an address that name nothing. */
const KIND = new Set(
  ['ул', 'улица', 'пр', 'пр-т', 'просп', 'проспект', 'пр-кт', 'д', 'дом', 'г', 'гор', 'город', 'көшесі', 'көш', 'даңғылы', 'даң', 'қаласы', 'қ', 'үй', 'пер', 'переулок', 'мкр', 'микрорайон', 'ықшам', 'ауданы', 'бульвар', 'б-р', 'бул', 'шоссе', 'ш', 'площадь', 'пл', 'здание', 'зд', 'st', 'street', 'ave', 'avenue', 'av', 'rd', 'road', 'blvd', 'city', 'с', 'село', 'пос', 'поселок', 'the', 'no'].map(fold),
);
const ROOM = /(?:^|[\s,])(?:оф(?:ис)?|кв(?:артира)?|каб(?:инет)?|кеңсе|пәтер|помещение|пом|office|apt|suite|room)\.?\s*№?\s*\d+\S*|(?:^|[\s,])\d+[- ]?(?:й\s)?(?:этаж|қабат|floor)|(?:^|[\s,])этаж\s*\d+/giu;
const HOUSE = /^\d+(?:[a-z]{1,2})?(?:[/-]\d*[a-z]?)?$/;
const words = (s: string) => fold(s).split(/[^\p{L}\p{N}/-]+/u).filter((w) => w && !KIND.has(w));

/** Two or fewer slips in a long word: "Мангилик" and "Мәңгілік". */
export function alike(a: string, b: string): boolean {
  if (a === b) return true;
  if (HOUSE.test(a) || HOUSE.test(b)) return false;
  const most = Math.min(a.length, b.length) >= 7 ? 2 : Math.min(a.length, b.length) >= 4 ? 1 : 0;
  if (!most || Math.abs(a.length - b.length) > most) return false;
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) next[j] = Math.min(row[j]! + 1, next[j - 1]! + 1, row[j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1));
    row = next;
  }
  return row[b.length]! <= most;
}
const within = (some: readonly string[], all: readonly string[]) => some.every((w) => all.some((x) => alike(w, x)));

const TOWNS = new Set(['city', 'town', 'village', 'hamlet', 'suburb']);
const AREAS = new Set(['country', 'region', 'district']);
const ROADS = /^(?:motorway|trunk|primary|secondary|tertiary|residential|pedestrian\w*|footway|track|path|cycleway|steps|service|\w*(?:road|street))$/;

export const languageOf = (s: string, own: Language): Language => (/[әғқңөұүһі]/i.test(s) ? 'kk' : /[а-яё]/i.test(s) ? (own === 'kk' ? 'kk' : 'ru') : /[a-z]/i.test(s) ? 'en' : own);

/** The town that is meant, or that there is no telling. */
export function judgeTown(city: string, country: string, hits: readonly Hit[]): Found {
  const wanted = words(city);
  const land = words(country);
  const good = hits.filter((h) => (TOWNS.has(h.class) || AREAS.has(h.class)) && (within(wanted, words(h.name)) || (h.score >= 0.9 && TOWNS.has(h.class))));
  const there = land.length ? good.filter((h) => within(land, words(`${h.address ?? ''} ${h.name}`))) : [];
  const first = there[0] ?? good[0];
  if (!first) return NONE;
  // Another town of the same name and as well known: which of them is not for a machine to say.
  const twin = !there.length && good.some((h) => h !== first && TOWNS.has(h.class) && within(words(first.name), words(h.name)) && first.score - h.score < 0.03 && haversine(h.position, first.position) > 50_000);
  return { sure: twin || AREAS.has(first.class) ? 'rough' : 'sure', at: first.position, as: [first.name, first.address].filter(Boolean).join(', ') };
}

/** `town`: where the town of the row is, if it is known. */
export function judgeAddress(a: Address, town: LngLat | null, hits: readonly Hit[]): Found {
  const all = words(a.address.replace(ROOM, ' '));
  const city = words(a.city);
  const house = [...all].reverse().find((w) => HOUSE.test(w));
  const street = all.filter((w) => !HOUSE.test(w) && !city.some((c) => alike(c, w)));
  let rough: Found = NONE;
  if (!street.length) return NONE;
  /** Without a town the same street and house may be in several: then none of them is certain. */
  let first: Hit | null = null;
  let answer: Found | null = null;
  for (const h of hits) {
    const has = words(`${h.name} ${h.address ?? ''}`);
    if (!within(street, has)) continue;
    // The same street is in every town.
    const inTown = town ? haversine(town, h.position) < 45_000 : !city.length || within(city, has);
    if (!inTown) continue;
    const as = [h.name, h.address].filter(Boolean).join(', ');
    const road = ROADS.test(h.class);
    if (house ? has.includes(house) && !road : !road && !AREAS.has(h.class) && h.score >= 0.75) {
      if (town || city.length) return { sure: 'sure', at: h.position, as };
      if (first && haversine(first.position, h.position) > 45_000) return { ...answer!, sure: 'rough' };
      first ??= h;
      answer ??= { sure: 'sure', at: h.position, as };
      continue;
    }
    if (rough === NONE && !AREAS.has(h.class)) rough = { sure: 'rough', at: h.position, as };
  }
  return answer ?? rough;
}

export class Busy extends Error {}

/** Asks the search of the map: not more than four questions at once, none of them twice, and all of them wait when the server asks for it. */
export function makeFinder(lang: Language, dataset: string, signal: AbortSignal, onWait: (seconds: number) => void = () => {}, sleep = pause) {
  let until = 0;
  let refused = 0;
  const known = new Map<string, Promise<Found>>();
  let sent = 0;
  let turn = 0;
  /** Everyone waits for a turn of their own. */
  const step = async () => {
    if (++sent <= PACE.burst) return;
    turn = Math.max(turn + PACE.ms, Date.now());
    const rest = turn - Date.now();
    if (rest > 0) await sleep(rest, signal);
  };

  const ask = async (q: string, near?: LngLat): Promise<Hit[]> => {
    for (;;) {
      signal.throwIfAborted();
      const rest = until - Date.now();
      if (rest > 0) {
        await sleep(rest, signal);
        continue;
      }
      await step();
      try {
        const hits = await search({ q: q.slice(0, 200), lang: languageOf(q, lang), limit: 6, near, dataset }, signal);
        refused = 0;
        onWait(0);
        return hits;
      } catch (e) {
        if (isAbort(e) || !(e instanceof ApiError)) throw e;
        if (e.status === 400 || e.status === 404) return [];
        if (e.status !== 429 && e.status !== 503) throw e;
        // Every question that was refused at the same moment counts once.
        if (Date.now() >= until && ++refused > 5) throw new Busy();
        const seconds = Math.min(60, e.retryAfter ?? 2 ** refused);
        until = Math.max(until, Date.now() + seconds * 1000);
        onWait(seconds);
      }
    }
  };
  /** Not every country has answered in time: what was not found may be found the second time. */
  const twice = async (q: string, judge: (hits: Hit[]) => Found, near?: LngLat): Promise<Found> => {
    const hits = await ask(q, near);
    const first = judge(hits);
    if (first.sure === 'sure' || !isPartial(hits)) return first;
    const second = judge(await ask(q, near));
    return second.sure === 'none' ? first : second;
  };
  const once = (key: string, f: () => Promise<Found>) => {
    let p = known.get(key);
    if (!p) known.set(key, (p = f()));
    return p;
  };
  const town = (city: string, country: string) => once(`town\n${fold(city)}\n${fold(country)}`, () => twice(city, (h) => judgeTown(city, country, h)));

  return async function findOne(a: Address): Promise<Found> {
    if (!a.address) return a.city ? town(a.city, a.country) : NONE;
    const t = a.city ? await town(a.city, a.country) : NONE;
    const near = t.sure === 'sure' ? t.at : null;
    const clean = a.address.replace(ROOM, ' ').replace(/\s+/g, ' ').replace(/[\s,]+$/, '');
    const named = !a.city || fold(clean).includes(fold(a.city)) ? clean : `${clean}, ${a.city}`;
    const found = await twice(named, (h) => judgeAddress(a, near, h), near ?? undefined);
    if (found.sure !== 'none') return found;
    if (t.at) return { ...t, sure: 'rough' };
    // "Астана, пр. Мангилик Ел 55": the town may stand among the parts.
    const alone = clean.split(',').map((x) => x.trim()).filter((x) => x.length > 2 && !/\d/.test(x));
    for (const part of alone.slice(0, 2)) {
      const maybe = await town(part.replace(/^(?:г|гор|город)\.?\s+/i, ''), a.country);
      if (maybe.sure === 'sure') {
        // With the town known the street may be found after all.
        const rest = clean.split(',').map((x) => x.trim()).filter((x) => x !== part).join(', ');
        const closer = rest ? await twice(`${rest}, ${part}`, (h) => judgeAddress({ ...a, city: part }, maybe.at, h), maybe.at!) : NONE;
        return closer.sure === 'none' ? { ...maybe, sure: 'rough' } : closer;
      }
    }
    return clean.includes(',') ? NONE : town(clean, a.country);
  };
}

function pause(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    const id = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => (clearTimeout(id), reject(new DOMException('', 'AbortError'))), { once: true });
  });
}

export function addressOf(t: Table, row: number): Address {
  const get = (role: 'address' | 'city' | 'region' | 'country') => {
    const c = roleOf(t, role);
    return c < 0 ? '' : String(t.cells[row]![c] ?? '').trim();
  };
  return { address: get('address'), city: get('city') || get('region'), country: get('country') };
}
export const keyOf = (a: Address) => [a.address, a.city, a.country].map((x) => fold(x).replace(/[\s.,]+/g, ' ').trim()).join('\n');

/** Gives each different address to `onFound` once; at most `AT_MOST` of them, the rest wait to be asked for. */
export async function findAll(list: readonly { key: string; address: Address }[], one: (a: Address) => Promise<Found>, onFound: (key: string, f: Found) => void) {
  const queue = [...list];
  await Promise.all(
    Array.from({ length: Math.min(AT_ONCE, queue.length) }, async () => {
      for (let next = queue.shift(); next; next = queue.shift()) {
        try {
          onFound(next.key, await one(next.address));
        } catch (e) {
          // One failure for good ends it for all: the others would only knock at the same door.
          queue.length = 0;
          throw e;
        }
      }
    }),
  );
}

/** The town in "от Астаны" or "from Astana": the word stands in some case, and the name of another place may look just like it. `own`: names that the table has. */
export async function townNamed(word: string, own: readonly string[], lang: Language, dataset: string, signal: AbortSignal): Promise<{ at: LngLat; name: string } | null> {
  const names = own.length ? own.slice(0, 3) : [...new Set([...forms(word), ...(/ая$/.test(word) ? [word.replace(/я$/, 'й')] : [])])];
  const all = await Promise.all(
    names.map(async (q) => (await search({ q, lang: languageOf(q, lang), limit: 6, dataset }, signal).catch((e) => (isAbort(e) ? Promise.reject(e) : []))).filter((h) => TOWNS.has(h.class) && fold(h.name) === fold(q))),
  );
  const best = all.flat().sort((a, b) => b.score - a.score)[0];
  return best ? { at: best.position, name: best.name } : null;
}
