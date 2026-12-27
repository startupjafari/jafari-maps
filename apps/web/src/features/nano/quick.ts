import type { Language, LngLat } from '@jafari/maps';
import { knowDict } from '../../i18n/nano-know';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { t } from '../../i18n';
import { isAbort, nearestSettlement, reverse } from '../../lib/api';
import { getMarks, getThing, nameOf } from '../../lib/catalog';
import { datasets } from '../../lib/data';
import { getAircraft, getSatellites } from '../../lib/flyers';
import { distance, haversine } from '../../lib/geo';
import { sky } from '../sky/store';
import { areaOf, offsetAt } from './answers';
import { eventName, factsOf, factText, happenings, type Place, squareAround } from './facts';
import { groundTrack } from './orbit';
import type { Answer, Doing } from './turns';

/*
 * Questions that are answered at once from what is counted here or lives on the map now: sums, the hour somewhere, the space station, launches.
 * Reading them is quick and without the network.
 */
export type Quick =
  | { is: 'sum'; said: string; value: number }
  | { is: 'time'; where: string }
  | { is: 'apart'; names: [string, string] }
  | { is: 'flight'; names: [string, string] }
  | { is: 'iss' | 'sats' | 'launch' | 'aurora' | 'world' | 'moon' | 'sun' | 'lands' | 'dollar' | 'tap' | 'foresee' | 'price' | 'ticket' | 'visa' }
  | { is: 'earth' }
  | { is: 'planes' | 'dense' | 'water'; where: string }
  | { is: 'point'; at: LngLat };

const L = '(?<!\\p{L})';
const R = '(?!\\p{L})';
const re = (s: string) => new RegExp(s, 'iu');
const TIME = re(`${L}(?:котор(?:ый|ого) (?:сейчас )?час|сколько (?:сейчас )?времени|какое (?:сейчас )?время${R}(?!.*(?:лучше|год|выйти|гулять|ехать))|время (?:сейчас )?(?:в|на)${R}|сағат (?:қанша|неше)${R}(?!.*шығ)|уақыт қанша|what time is it|what(?:'s| is) the time|(?:current|local) time)`);
const APART = re(`${L}(?:разниц\\p{L}* (?:во|по|в) времени|разниц\\p{L}* между (?:часов|врем)|разниц\\p{L}* в часах|уақыт айырма\\p{L}*|time difference|difference in time|hours? ahead)`);
const FLIGHT = re(`${L}(?:(?:сколько|как долго|долго ли)(?: по времени)? (?:лететь|летит|длится пер[её]л[её]т)|время (?:пер[её])?л[её]та|қанша ұшады|ұшу қанша|how long (?:is the flight|does it take to fly|to fly)|flight time)`);
const ISS = re(`${L}(?:мкс|космическ\\p{L}+ станци\\p{L}*|хғс|ғарыш станция\\p{L}*|iss|space station)${R}`);
const WHERE = re(`${L}(?:где|над (?:чем|каким|какой)|қайда|қай жерде|where)${R}`);
const LAUNCH = re(`${L}(?:следующ\\p{L}+ (?:космическ\\p{L}+ )?(?:запуск|старт)\\p{L}*|когда .{0,30}(?:запуск|старт\\p{L}* ракет|запустят)|ближайш\\p{L}+ (?:запуск|старт)\\p{L}*|келесі ұшыру|next (?:rocket )?launch|when .{0,30}(?:launch|rocket))`);
const AURORA = re(`${L}(?:северн\\p{L}+ сияни\\p{L}*|полярн\\p{L}+ сияни\\p{L}*|полярлық шұғыла\\p{L}*|aurora|northern lights)`);
const SEEN = re(`${L}(?:сегодня|сейчас|увидеть|видно|посмотреть|где|бүгін|қазір|көруге|қайда|today|tonight|now|see|where)${R}`);
const WORLD = re(`^\\s*(?:а |ну )?(?:что (?:сейчас |сегодня |нового |интересного )*(?:происходит|случилось|творится|нового)(?: (?:сейчас|сегодня|прямо сейчас|в мире|на планете|на земле|вокруг|интересного))*|что (?:нового )?в мире(?: сегодня| сейчас| происходит| нового)*|какие новости.*|әлемде (?:қазір )?не болып жатыр.*|what(?:'s| is) (?:happening|going on|new)(?: (?:now|right now|today|in the world|around the world|on earth|on the planet))*)[?!. ]*$`);
const MOON = re(`${L}(?:до луны|от земли до луны|айға дейін|to the moon|(?:from|between) (?:the )?earth (?:to|and) (?:the )?moon)${R}`);
const SUN = re(`${L}(?:до солнца|күнге дейін|to the sun)${R}`);
const FAR = re(`${L}(?:сколько|как далеко|расстояни\\p{L}*|қанша|қашықтық|how far|distance|how many)${R}`);
const LANDS = re(`${L}(?:сколько (?:всего )?(?:стран|государств)(?: (?:всего|существует|есть))?(?: (?:в мире|на земле|на планете|всего))*|(?:әлемде|дүниежүзінде) (?:қанша|неше) (?:ел|мемлекет)(?: бар)?|how many (?:countries|states)(?: are there)?(?: (?:in the world|on earth|in total))?)[?!. ]*$`);
const DOLLAR = re(`${L}(?:курс\\p{L}* (?:доллар|евро|рубл|тенге|валют|юан)\\p{L}*|(?:доллар|евро)\\p{L}* (?:сейчас |сегодня )?(?:курс|стоит)|сколько (?:сейчас )?стоит (?:доллар|евро)|(?:доллар|еуро) (?:бағамы|қанша)|валюта бағамы|exchange rate|dollar rate)`);
const FORESEE = re(`(?:когда|будет ли|қашан|when|will there be|предска|прогноз|болжа|predict).{0,40}(?:землетряс|жер сілкін|earthquake)`);
const DENSE = re(`${L}(?:плотност\\p{L}* населени\\p{L}*|халық\\p{L}* тығызды\\p{L}*|population density)`);
const WATER = re(`(?:температур\\p{L}*|т[её]пл\\p{L}*|холодн\\p{L}*|градус\\p{L}*|temperature|warm|cold|жылы|суық).{0,14}(?:вод[аыеу]|море|судың|су |water|sea)(?!\\p{L})|су температурасы`);
const SATS = re(`(?:сколько|чьи|қанша|how many|whose).{0,30}(?:спутник\\p{L}*|жерсерік\\p{L}*|satellites?)(?!.*(?:юпитер|сатурн|марс|уран|нептун|jupiter|saturn|mars|neptune|planet))`);
const TAP = re(`из[- ]под крана|водопроводн\\p{L}* вод|вод\\p{L}* из крана|құбыр су|шүмек\\p{L}* су|tap water`);
const PAST = re(`${L}(?:был[оаи]?|последн\\p{L}*|прошл\\p{L}*|произошл\\p{L}*|случил\\p{L}*|болды|болған|соңғы|was|last|did)${R}`);
const PRICE = re(`${L}(?:сколько стоит|сколько стоят|какая цена|какие цены|цен[аы] (?:на|за)|поч[её]м(?!у)|қанша тұрады|бағасы қанша|how much (?:is|does|are)(?! (?:it )?(?:rain|snow|people))|price of|cost of)`);
const TICKET = re(`${L}(?:(?:где|как) (?:\\p{L}+ )?купить билет\\p{L}*|билет\\p{L}* (?:на (?:самол[её]т|поезд)|купить)|купить билет\\p{L}*|билет\\p{L}* қайдан|buy (?:a |plane |train |air )*tickets?)`);
const VISA = re(`${L}(?:виз[аыуе]|визасыз|безвиз\\p{L}*|visas?)${R}`);
const PLANES = re(`${L}(?:(?:какие|сколько|что за|есть ли) .{0,20}самол[её]т\\p{L}*|қандай ұшақ\\p{L}*|қанша ұшақ|(?:which|what|how many) .{0,14}(?:planes|aircraft|airplanes)|кто летит|что летит)`);
const EARTH = re(`${L}(?:сколько лет (?:наш\\p{L}+ )?(?:планете )?земле|возраст (?:планеты )?земли|жердің жасы|how old is (?:the |our )?(?:planet )?earth|age of the earth)${R}`);
const POINT = /(?<![\d.])(-?\d{1,2}[.,]\d{1,8})\s*(?:°\s*)?[,; ]\s*(-?\d{1,3}[.,]\d{1,8})(?![\d.])/;

const NUMBER: Record<string, string> = { плюс: '+', минус: '-', 'умножить на': '*', 'умноженное на': '*', умножить: '*', 'разделить на': '/', 'деленное на': '/', 'делить на': '/', разделить: '/', 'в квадрате': '^2', times: '*', 'multiplied by': '*', plus: '+', minus: '-', 'divided by': '/', көбейту: '*', қосу: '+' };
/** "Сколько будет 25 умножить на 17": only numbers and signs may be left. */
export function sumIn(text: string): { said: string; value: number } | null {
  let s = text.toLowerCase().replace(/ё/g, 'е').replace(/[?=!]/g, ' ').replace(/^\s*(?:а |ну )?(?:сколько (?:будет|это)?|посчитай|вычисли|чему равно|чему равен|қанша болады|how much is|what is|what's|calculate|compute|сколько)\s+/u, '');
  const percent = /^\s*([\d.,]+)\s*(?:%|процент\p{L}*|percent)\s*(?:от|of|из)\s*([\d., ]+?)\s*$/u.exec(s);
  const n = (x: string) => Number(x.replace(/\s/g, '').replace(',', '.'));
  if (percent) return { said: s.trim(), value: (n(percent[1]!) * n(percent[2]!)) / 100 };
  for (const [from, to] of Object.entries(NUMBER)) s = s.replaceAll(from, ` ${to} `);
  s = s.replace(/[×х](?=\s*\d)/g, '*').replace(/[÷:]/g, '/').replace(/(\d),(\d)/g, '$1.$2').replace(/(\d)\s+(?=\d{3}(?!\d))/g, '$1').trim();
  if (!/^[\d.+\-*/^() ]+$/.test(s) || !/\d\s*[+\-*/^]\s*[\d(]/.test(s) || s.length > 80) return null;
  const parts = s.match(/\d+(?:\.\d+)?|[+\-*/^()]/g) ?? [];
  let i = 0;
  const atom = (): number => {
    const p = parts[i++];
    if (p === '-') return -atom();
    if (p === '(') {
      const v = add();
      return parts[i++] === ')' ? v : NaN;
    }
    return p === undefined ? NaN : Number(p);
  };
  const power = (): number => {
    const v = atom();
    return parts[i] === '^' ? (i++, v ** power()) : v;
  };
  const times = (): number => {
    let v = power();
    while (parts[i] === '*' || parts[i] === '/') v = parts[i++] === '*' ? v * power() : v / power();
    return v;
  };
  const add = (): number => {
    let v = times();
    while (parts[i] === '+' || parts[i] === '-') v = parts[i++] === '+' ? v + times() : v - times();
    return v;
  };
  const value = add();
  return i === parts.length && Number.isFinite(value) ? { said: s.replace(/\s+/g, ' ').replace(/\*/g, '×').replace(/\//g, '÷'), value } : null;
}

/** `names`: places that the words speak of, in their order. */
export function readQuick(text: string, names: readonly string[], nameIn: (text: string) => string | null): Quick | null {
  const sum = sumIn(text);
  if (sum) return { is: 'sum', ...sum };
  const one = () => names[0] ?? nameIn(text);
  if (APART.test(text) && names.length > 1) return { is: 'apart', names: [names[0]!, names[1]!] };
  if (TIME.test(text)) {
    const where = one();
    return where ? { is: 'time', where } : null;
  }
  if (FAR.test(text) && MOON.test(text)) return { is: 'moon' };
  if (FAR.test(text) && SUN.test(text)) return { is: 'sun' };
  if (FLIGHT.test(text) && names.length > 1) return { is: 'flight', names: [names[0]!, names[1]!] };
  if (ISS.test(text) && WHERE.test(text)) return { is: 'iss' };
  if (SATS.test(text) && !names.length) return { is: 'sats' };
  if (LAUNCH.test(text)) return { is: 'launch' };
  if (AURORA.test(text) && SEEN.test(text)) return { is: 'aurora' };
  if (WORLD.test(text)) return { is: 'world' };
  if (LANDS.test(text)) return { is: 'lands' };
  if (FORESEE.test(text) && !PAST.test(text)) return { is: 'foresee' };
  if (TAP.test(text)) return { is: 'tap' };
  if (DOLLAR.test(text)) return { is: 'dollar' };
  if (TICKET.test(text)) return { is: 'ticket' };
  if (VISA.test(text)) return { is: 'visa' };
  if (PRICE.test(text)) return { is: 'price' };
  if (DENSE.test(text) && names.length === 1) return { is: 'dense', where: names[0]! };
  if (WATER.test(text) && one()) return { is: 'water', where: one()! };
  if (EARTH.test(text)) return { is: 'earth' };
  if (PLANES.test(text) && names.length) return { is: 'planes', where: names[0]! };
  const p = POINT.exec(text);
  if (p && /\?|что|где|покажи|какой|what|where|show|не бар|қай/iu.test(text)) {
    const [lat, lon] = [p[1]!, p[2]!].map((x) => Number(x.replace(',', '.'))) as [number, number];
    if (Math.abs(lat) <= 85 && Math.abs(lon) <= 180) return { is: 'point', at: [lon, lat] };
  }
  return null;
}

// ------------------------------------------------------------------ answering --
type Said = { answer: Answer; places?: Place[]; topic?: 'satellites' | 'aircraft' | 'launches' };
const dataset = () => datasets.get().current?.id ?? '';

const utc = (min: number) => `UTC${min < 0 ? '−' : '+'}${Math.floor(Math.abs(min) / 60)}${min % 60 ? `:${String(Math.abs(min) % 60).padStart(2, '0')}` : ''}`;
const clockAt = (min: number, lang: Language) => {
  const at = new Date(Date.now() + min * 60_000);
  const l = lang === 'en' ? 'en-GB' : 'ru';
  return {
    time: new Intl.DateTimeFormat(l, { hour: '2-digit', minute: '2-digit', timeZone: 'UTC' }).format(at),
    day: new Intl.DateTimeFormat(l, { day: 'numeric', month: lang === 'kk' ? '2-digit' : 'long', ...(lang !== 'kk' && { weekday: 'long' }), timeZone: 'UTC' }).format(at).replace(/^./, (c) => c.toUpperCase()),
  };
};

/** `find`: a place by its name, as the answers look for one. */
export async function sayQuick(q: Quick, d: Doing, find: (name: string) => Promise<Place>): Promise<Said | null> {
  const { lang, signal } = d;
  const w = knowDict[lang];
  const f = makeFormat(lang, t().units);
  switch (q.is) {
    case 'sum': return { answer: { title: `${q.said} = ${num(lang, q.value, Number.isInteger(q.value) ? 0 : 4)}`, text: '', note: w.sum } };
    case 'time': {
      const p = await find(q.where);
      const [min, other] = await offsetAt(p);
      if (min === undefined) return null;
      const c = clockAt(min, lang);
      return { answer: { title: w.time(p.name, c.time), text: [w.timeText(c.day, utc(min)), other !== undefined && w.edge].filter(Boolean).join(' '), note: w.zone }, places: [p] };
    }
    case 'apart': {
      const [a, b] = await Promise.all(q.names.map(find)) as [Place, Place];
      const [[x], [y]] = await Promise.all([offsetAt(a), offsetAt(b)]);
      if (x === undefined || y === undefined) return null;
      const by = Math.abs(x - y);
      const rows = [[a, x], [b, y]].map(([p, m]) => ({ name: (p as Place).name, value: `${clockAt(m as number, lang).time} · ${utc(m as number)}`, place: p as Place }));
      const [early, late] = x > y ? [a, b] : [b, a];
      return { answer: { title: by ? w.ahead(early.name, late.name, w.hours(Math.floor(by / 60), by % 60)) : w.sameTime(a.name, b.name), text: '', rows, note: w.zone }, places: [a, b] };
    }
    case 'flight': {
      const [a, b] = await Promise.all(q.names.map(find)) as [Place, Place];
      const m = distance(a.at, b.at);
      const minutes = Math.round((m / 800_000 * 60 + 30) / 10) * 10;
      return { answer: { title: `${a.name} — ${b.name}: ${w.flight(w.hours(Math.floor(minutes / 60), minutes % 60)).toLowerCase()}`, text: w.flightText(f.distance(m)) }, places: [a, b] };
    }
    case 'moon': return { answer: { title: w.moon, text: w.moonText } };
    case 'sun': return { answer: { title: w.sunFar, text: w.sunText } };
    case 'lands': return { answer: { title: w.world('195'), text: w.worldText } };
    case 'tap': return { answer: { title: w.tap, text: w.tapText } };
    case 'foresee': return { answer: { title: w.foresee, text: w.foreseeText } };
    case 'dollar': return { answer: { title: w.dollar, text: w.dollarText } };
    case 'price': return { answer: { title: w.price, text: w.priceText } };
    case 'ticket': return { answer: { title: w.ticket, text: w.ticketText } };
    case 'visa': return { answer: { title: w.visa, text: w.visaText } };
    case 'point': {
      const [hit] = await reverse(q.at, lang, dataset(), 1, signal);
      const town = await nearestSettlement(q.at, lang, dataset(), signal).catch(() => null);
      const at = `${num(lang, q.at[1], 5)}, ${num(lang, q.at[0], 5)}`;
      const name = [hit && hit.distance! < 500 && [hit.name, hit.address].filter(Boolean).join(', '), !hit?.address && town?.name].filter(Boolean).join(' · ') || w.point(at);
      return { answer: { title: name, text: w.point(at), rows: town ? [{ name: town.name, value: f.distance(town.distance ?? 0), place: { name: town.name, at: town.position, class: town.class, bounds: town.bbox, land: null } }] : [], note: '© OpenStreetMap' }, places: [{ name, at: q.at, class: 'place', bounds: null, land: null }] };
    }
    case 'iss': {
      const s = (sky.get().satellites ?? (await getSatellites(signal))).byId.get(25544);
      if (!s) return null;
      const at = groundTrack(s.orbit, Date.now() / 1000);
      const town = await nearestSettlement(at, lang, dataset(), signal).catch(() => null);
      const spot = w.issSea(`${num(lang, Math.abs(at[1]), 1)}° ${at[1] < 0 ? { ru: 'ю. ш.', kk: 'о. е.', en: 'S' }[lang] : { ru: 'с. ш.', kk: 'с. е.', en: 'N' }[lang]}`, `${num(lang, Math.abs(at[0]), 1)}° ${at[0] < 0 ? { ru: 'з. д.', kk: 'б. б.', en: 'W' }[lang] : { ru: 'в. д.', kk: 'ш. б.', en: 'E' }[lang]}`);
      const place: Place = { name: s.name, at, class: 'region', bounds: [at[0] - 20, Math.max(-80, at[1] - 16), at[0] + 20, Math.min(80, at[1] + 16)], land: null };
      return { answer: { title: w.iss(town?.name && town.distance! < 3_000_000 ? w.issNear(town.name, f.distance(town.distance!)) : spot), text: `${great(spot)}. ${w.issText}`, note: w.issNote }, places: [place], topic: 'satellites' };
    }
    case 'sats': {
      const { all, source } = sky.get().satellites ?? (await getSatellites(signal));
      if (!all.length) return null;
      const by = new Map<string, number>();
      // "STARLINK-1234", "GPS BIIR-2": the first word is the family.
      for (const s of all) {
        const family = /^[A-Za-z]{3,}/.exec(s.name)?.[0].toUpperCase();
        if (family) by.set(family, (by.get(family) ?? 0) + 1);
      }
      const rows = [...by].sort((a, b) => b[1] - a[1]).slice(0, 6).map(([name, n]) => ({ name, value: num(lang, n) }));
      return { answer: { title: w.sats(num(lang, all.length)), text: w.satsText, rows, note: source?.attribution ?? undefined }, topic: 'satellites' };
    }
    case 'launch': {
      const marks = (await getMarks({ dataset: dataset(), layers: ['launch-library'], bbox: [-180, -85, 180, 85], zoom: 22, among: 1, beside: [], q: '', lang }, signal))['launch-library']?.marks ?? [];
      const cards = (await Promise.all(marks.filter((m) => m.id && !['success', 'failure', 'partial'].includes(m.category ?? '')).slice(0, 40).map((m) => getThing({ source: 'launch-library', id: m.id! }, lang, signal).catch(() => null)))).filter((c) => c !== null);
      const next = cards.flatMap((c) => [...(c.planned && !c.planned.over ? [{ names: c.names, at: c.planned.at, where: c.position }] : []), ...c.beside.filter((b) => !b.planned.over).map((b) => ({ names: b.names, at: b.planned.at, where: c.position }))]).filter((x) => x.at > Date.now()).sort((a, b) => a.at - b.at).filter((x, i, all) => !all.slice(0, i).some((y) => y.at === x.at && nameOf(y.names, lang, '') === nameOf(x.names, lang, '')));
      const [first] = next;
      if (!first) return { answer: { title: w.launchNone, text: '' }, topic: 'launches' };
      const town = await nearestSettlement(first.where, lang, dataset(), signal).catch(() => null);
      const name = (x: typeof first) => nameOf(x.names, lang, '').replace(' | ', ' — ');
      const placed = (x: typeof first): Place => ({ name: name(x), at: x.where, class: 'event', bounds: squareAround(x.where, 60), land: null });
      return { answer: { title: w.launch(name(first)), text: w.launchText(great(f.date(first.at, true)), town?.name ?? ''), rows: next.slice(0, 5).map((x) => ({ name: name(x), value: f.date(x.at, true), place: placed(x) })), note: 'Launch Library 2, The Space Devs' }, places: [placed(first)], topic: 'launches' };
    }
    case 'aurora': {
      const got = await getMarks({ dataset: dataset(), layers: ['noaa-aurora'], bbox: [-180, -85, 180, 85], zoom: 2, among: 1, beside: [], q: '', lang }, signal).catch(() => null);
      if (!got) return null;
      const yes = (got['noaa-aurora']?.total ?? 0) > 0;
      const place: Place = { name: { ru: 'Арктика', kk: 'Арктика', en: 'The Arctic' }[lang], at: [20, 68], class: 'region', bounds: [-15, 56, 50, 78], land: null };
      return { answer: { title: w.aurora(yes), text: w.auroraText, note: w.auroraNote }, places: [place] };
    }
    case 'earth': return { answer: { title: w.earth(num(lang, 4.54, 2)), text: w.earthText, note: w.facts } };
    case 'planes': {
      const p = await find(q.where);
      const area = await areaOf(p, 300);
      const [west, south, east, north] = area.box;
      const radius = Math.min(4_000_000, haversine([west, south], [east, north]) / 2);
      const middle: LngLat = [(west + east) / 2, (south + north) / 2];
      const look = () => getAircraft({ at: middle, radius }, signal).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
      let sight = await look();
      // The server asks for one part of the sky after another: what is not asked yet is not empty.
      for (const till = Date.now() + 20_000; sight?.unknown && Date.now() < till && !signal.aborted; ) {
        await new Promise((r) => setTimeout(r, Math.min(3, Math.max(1, sight!.next)) * 1000));
        sight = (await look()) ?? sight;
      }
      const all = (sight?.aircraft ?? []).filter((a) => !a.ground && area.has(a.position));
      if (!all.length && (!sight || sight.unknown)) return { answer: { title: w.planesLater(p.name), text: w.planesLaterText, note: w.planesNote }, places: [p], topic: 'aircraft' };
      if (!all.length) return { answer: { title: w.noPlanes(p.name), text: w.planesText, note: w.planesNote }, places: [p], topic: 'aircraft' };
      const rows = all.slice(0, 8).map((a) => ({ name: [a.flight ?? a.registration ?? a.id.toUpperCase(), a.description ?? a.model].filter(Boolean).join(' · '), value: a.altitude === null ? '' : f.distance(a.altitude), place: { name: a.flight ?? a.id, at: a.position, class: 'event', bounds: null, land: null } as Place }));
      return { answer: { title: w.planes(num(lang, all.length), p.name), text: w.planesText, rows, note: w.planesNote }, places: [p], topic: 'aircraft' };
    }
    case 'dense': {
      const p = await find(q.where);
      const got = (await factsOf(p, lang, signal)).find((x) => x.id === 'density');
      return got ? { answer: { title: w.dense(factText(got, lang), p.name), text: '' }, places: [p] } : null;
    }
    case 'water': {
      const p = await find(q.where);
      const air = (await factsOf(p, lang, signal).catch(() => [])).find((x) => x.id === 'temperature');
      return { answer: { title: w.water(p.name), text: air ? w.waterText(factText(air, lang)) : '' }, places: [p] };
    }
    case 'world': {
      const ask = { quakes: { ru: 'Самое сильное землетрясение сегодня', kk: 'Ең күшті жер сілкінісі', en: 'The strongest earthquake' }, fires: { ru: 'Покажи пожары в мире', kk: 'Әлемдегі өрттерді көрсет', en: 'Show the fires of the world' }, storms: { ru: 'Покажи ураганы', kk: 'Дауылдарды көрсет', en: 'Show the storms' }, volcanoes: { ru: 'Какие вулканы извергаются?', kk: 'Қандай жанартаулар атқылап жатыр?', en: 'Which volcanoes are erupting?' } } as const;
      const topics = ['quakes', 'fires', 'storms', 'volcanoes'] as const;
      const got = await Promise.all(topics.map((topic) => happenings(topic, null, lang, signal).catch(() => null)));
      const names = [w.nowRows.quake, w.nowRows.fire, w.nowRows.storm, w.nowRows.volcano];
      const rows = got.flatMap((h, i) => {
        const fact = i ? h?.facts[0] : h?.facts.find((x) => x.id === 'strongest');
        return fact ? [{ name: names[i]!, value: `${factText(fact, lang)}${!i && h?.top[0] ? ` · ${eventName(h.top[0], lang)}` : ''}`, ask: ask[topics[i]!][lang] }] : [];
      });
      if (!rows.length) return null;
      const top = got[0]?.top[0];
      return { answer: { title: w.now, text: w.nowText, rows }, places: top ? [{ name: eventName(top, lang), at: top.position, class: 'event', bounds: squareAround(top.position, 900), land: null }] : [] };
    }
  }
}
const great = (s: string) => (s ? s[0]!.toUpperCase() + s.slice(1) : s);
