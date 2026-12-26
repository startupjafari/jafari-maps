import type { Language } from '@jafari/maps';
import { type MindDict, mindDict } from '../../i18n/nano-mind';
import type { Place } from './facts';
import { fold, NAMED, spot, type Spotted } from './names';
import { readSimply, type Plan, topicOf } from './plan';
import { readQuestionText } from './questions';

/*
 * When it is better to ask than to guess: one name of several places that are about equally known, or two places and not a word of what to do
 * with them. What is clear is not asked about: a capital, a place that is much larger than its namesakes, a word like "city" or "state".
 */

type Kind = keyof MindDict['kinds'];
interface Option {
  is: Kind;
  names: Record<Language, string>;
  /** Where it is, in words. */
  in?: Record<Language, string>;
  /** `null`: the map finds it by its name. */
  at: readonly [number, number] | null;
  bounds?: readonly [number, number, number, number];
  /** These words in the request mean this one. */
  hint: RegExp;
}
const w = (ru: string, kk: string, en: string): Record<Language, string> => ({ ru, kk, en });
const USA = w('США', 'АҚШ', 'USA');
interface Doubtful {
  /** As it is written, `fold`ed. */
  said: RegExp;
  /** The places lie beside each other: it matters only when the place itself is asked for. */
  near?: boolean;
  options: readonly Option[];
}
const DOUBTFUL: readonly Doubtful[] = [
  { said: /^georgia$/, options: [
    { is: 'country', names: w('Грузия', 'Грузия', 'Georgia'), in: w('Кавказ', 'Кавказ', 'Caucasus'), at: null, hint: /country|caucas|tbilisi|batumi/ },
    { is: 'state', names: w('Джорджия', 'Джорджия', 'Georgia'), in: USA, at: [-83.4, 32.7], bounds: [-85.6, 30.35, -80.8, 35], hint: /state|usa?(?![a-z])|america|atlanta|savannah/ },
  ] },
  { said: /^st petersburg$/, options: [
    { is: 'city', names: w('Санкт-Петербург', 'Санкт-Петербург', 'Saint Petersburg'), in: w('Россия', 'Ресей', 'Russia'), at: [30.32, 59.94], hint: /russia|neva|baltic|moscow/ },
    { is: 'city', names: w('Сент-Питерсберг', 'Сент-Питерсберг', 'St. Petersburg'), in: w('Флорида, США', 'Флорида, АҚШ', 'Florida, USA'), at: [-82.64, 27.77], hint: /florida|(?<![a-z])fl(?![a-z])|usa?(?![a-z])|tampa/ },
  ] },
  { said: /^(конго|congo)$/, options: [
    { is: 'country', names: w('ДР Конго', 'Конго Демократиялық Республикасы', 'DR Congo'), in: w('столица Киншаса', 'астанасы — Киншаса', 'capital Kinshasa'), at: null, hint: /демократ|киншас|democratic|kinshasa|(?<![a-z])dr/ },
    { is: 'country', names: w('Республика Конго', 'Конго Республикасы', 'Republic of the Congo'), in: w('столица Браззавиль', 'астанасы — Браззавиль', 'capital Brazzaville'), at: null, hint: /браззавил|brazzaville/ },
  ] },
  { said: /^(виктория|victoria)$/, options: [
    { is: 'lake', names: w('Виктория', 'Виктория', 'Lake Victoria'), in: w('Африка', 'Африка', 'Africa'), at: [33, -1], bounds: [31.6, -3, 34.9, 0.5], hint: /озер|көл|lake/ },
    { is: 'falls', names: w('Виктория', 'Виктория', 'Victoria Falls'), in: w('Замбия и Зимбабве', 'Замбия мен Зимбабве', 'Zambia and Zimbabwe'), at: [25.857, -17.924], hint: /водопад|сарқырама|falls/ },
    { is: 'state', names: w('Виктория', 'Виктория', 'Victoria'), in: w('Австралия', 'Аустралия', 'Australia'), at: [144.6, -36.9], bounds: [141, -39.2, 150, -34], hint: /штат|state|австрал|аустрал|austral|melbourne|мельбурн/ },
    { is: 'city', names: w('Виктория', 'Виктория', 'Victoria'), in: w('Канада', 'Канада', 'Canada'), at: [-123.365, 48.428], hint: /канад|canad|vancouver|ванкувер/ },
  ] },
  { said: /^(гранада|granada)$/, options: [
    { is: 'city', names: w('Гранада', 'Гранада', 'Granada'), in: w('Испания', 'Испания', 'Spain'), at: [-3.6, 37.18], hint: /испан|spain|андалус|andalus|альгамбр|alhambra/ },
    { is: 'city', names: w('Гранада', 'Гранада', 'Granada'), in: w('Никарагуа', 'Никарагуа', 'Nicaragua'), at: [-85.95, 11.93], hint: /никарагуа|nicaragua/ },
  ] },
  { said: /^(кордова|cordoba)$/, options: [
    { is: 'city', names: w('Кордова', 'Кордова', 'Córdoba'), in: w('Испания', 'Испания', 'Spain'), at: [-4.78, 37.89], hint: /испан|spain|андалус|andalus/ },
    { is: 'city', names: w('Кордова', 'Кордова', 'Córdoba'), in: w('Аргентина', 'Аргентина', 'Argentina'), at: [-64.18, -31.42], hint: /аргентин|argentin/ },
  ] },
  { said: /^(сальвадор|salvador)$/, options: [
    { is: 'country', names: w('Сальвадор', 'Сальвадор', 'El Salvador'), in: w('Центральная Америка', 'Орталық Америка', 'Central America'), at: null, hint: /стран|(?<![а-яё])ел(?![а-яё])|country|центральн|central/ },
    { is: 'city', names: w('Сальвадор', 'Сальвадор', 'Salvador'), in: w('Бразилия', 'Бразилия', 'Brazil'), at: [-38.5, -12.97], hint: /бразил|brazil/ },
  ] },
  { said: /^(балхаш|балкаш|balkhash)$/, near: true, options: [
    { is: 'lake', names: w('Балхаш', 'Балқаш көлі', 'Lake Balkhash'), in: w('Казахстан', 'Қазақстан', 'Kazakhstan'), at: [74.55, 46.38], bounds: [73.2, 44.9, 79.4, 47], hint: /озер|көл|lake/ },
    { is: 'city', names: w('Балхаш', 'Балқаш', 'Balkhash'), in: w('Карагандинская область', 'Қарағанды облысы', 'Karaganda Region'), at: [74.98, 46.85], hint: /город|қала|city|town/ },
  ] },
  { said: /^(байконур|байконыр|baikonur)$/, near: true, options: [
    { is: 'spaceport', names: w('Космодром Байконур', 'Байқоңыр ғарыш айлағы', 'Baikonur Cosmodrome'), at: [63.31, 45.96], hint: /космодром|ракет|запуск|старт|ғарыш|зымыран|cosmodrome|rocket|launch|space/ },
    { is: 'city', names: w('Байконур', 'Байқоңыр', 'Baikonur'), in: w('Казахстан', 'Қазақстан', 'Kazakhstan'), at: [63.31, 45.62], hint: /город|қала|city|town/ },
  ] },
];
/** Regions of Kazakhstan that people call by their main city: `city, region` in three languages. */
const OBLASTS: readonly (readonly [string, Record<Language, string>])[] = [
  ['Pavlodar', w('Павлодарская область', 'Павлодар облысы', 'Pavlodar Region')], ['Karaganda', w('Карагандинская область', 'Қарағанды облысы', 'Karaganda Region')], ['Kostanay', w('Костанайская область', 'Қостанай облысы', 'Kostanay Region')],
  ['Aktobe', w('Актюбинская область', 'Ақтөбе облысы', 'Aktobe Region')], ['Atyrau', w('Атырауская область', 'Атырау облысы', 'Atyrau Region')], ['Kyzylorda', w('Кызылординская область', 'Қызылорда облысы', 'Kyzylorda Region')],
  ['Turkistan', w('Туркестанская область', 'Түркістан облысы', 'Turkistan Region')], ['Semey', w('Абайская область', 'Абай облысы', 'Abai Region')],
];

/** The place that was chosen for a name of the request. */
export interface Chosen {
  said: string;
  /** `null`: it is to be found by `name`. */
  place: Place | null;
  name: string;
}
export type Doubt = { rows: readonly { name: string; value: string; chosen?: Chosen; plan?: Plan }[] } | { chosen: Chosen };

function chosenOf(said: string, o: Option, lang: Language): Chosen {
  const name = o.names[lang];
  const wide = !!o.bounds;
  const at = o.at && ([...o.at] as [number, number]);
  return { said, name, place: at && { name, at, class: wide ? 'region' : o.is === 'city' ? 'city' : 'place', bounds: o.bounds ? ([...o.bounds] as [number, number, number, number]) : null, land: null, ...(wide && { wide }), sub: capital(mindDict[lang].kinds[o.is]) } };
}
const capital = (s: string) => s[0]!.toUpperCase() + s.slice(1);

/** Nothing but the names: "Алматы Астана", "Oslo – Bergen". */
const only = (text: string, of: readonly Spotted[]) => !/[\p{L}\p{N}]/u.test(of.reduceRight((s, x) => s.slice(0, x.start) + s.slice(x.end), text));

/** What is to be asked before a request is carried out; `chosen`: another word of it tells already. `null`: nothing. */
export function doubtIn(text: string, lang: Language): Doubt | null {
  const places = spot(text);
  const d = mindDict[lang];
  if (places.length === 2 && only(text, places) && !/[,;]/.test(text)) {
    const names = places.map((p) => p.name);
    if (names[0] === names[1]) return null;
    const as = (what: Plan['do'], [name, value]: readonly [string, string]) => ({ name, value, plan: { do: what, places: names, topic: null } });
    return { rows: [as('route', d.way), as('compare', d.versus), as('tour', d.both)] };
  }
  const known = places.map((p) => {
    // As it is typed: "St Petersburg" may be the one of Florida, "Saint Petersburg" is not.
    const typed = fold(text.slice(p.start, p.end)).replace(/[^\p{L}]+/gu, ' ').trim();
    return DOUBTFUL.find((x) => x.said.test(typed) || (x.said.test(fold(p.name)) && !/petersburg/.test(typed)));
  });
  const at = known.findIndex((x) => x);
  const place = places[Math.max(0, at)];
  if (!place) return null;
  const words = `${text.slice(0, place.start)} ${text.slice(place.end)}`.toLowerCase();
  const rest = `${words} ${fold(words)}`;
  const found = known[at];
  if (found) {
    const meant = found.options.filter((o) => o.hint.test(rest));
    if (meant.length === 1) return { chosen: chosenOf(place.name, meant[0]!, lang) };
    // Another place says which one, or there is more to it than one place.
    if (places.length > 1) return null;
    // Beside each other, the weather and the way are nearly the same.
    if (found.near) {
      const q = readQuestionText(text);
      if (topicOf(text) || (q && q.is !== 'about') || !['fly', undefined].includes(readSimply(text).plan?.do)) return null;
    }
    return { rows: found.options.map((o) => ({ name: o.names[lang], value: [d.kinds[o.is], o.in?.[lang]].filter(Boolean).join(', '), chosen: chosenOf(place.name, o, lang) })) };
  }
  if (places.length > 1) return null;
  const oblast = place.of.city?.land === 'KAZ' && only(text, places) ? OBLASTS.find(([en]) => en === place.of.city!.names.en)?.[1] : null;
  if (!oblast) return null;
  const { names, at: spotAt } = place.of.city!;
  return {
    rows: [
      { name: names[lang], value: d.kinds.city, chosen: { said: place.name, name: names[lang], place: { name: names[lang], at: spotAt, class: 'city', bounds: null, land: null } } },
      { name: oblast[lang], value: d.kinds.oblast, chosen: { said: place.name, name: oblast[lang], place: null } },
    ],
  };
}

/** Whether a name of the plan is the one that was chosen. */
export const isChosen = (name: string, c: Chosen) => fold(name) === fold(c.said) || NAMED.some((n) => [n.names.ru, n.names.kk, n.names.en].flat().some((x) => x === name) && [n.names.ru, n.names.kk, n.names.en].flat().some((x) => x === c.said));
