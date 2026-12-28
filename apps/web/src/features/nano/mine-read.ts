import type { Hazard } from './mine-events';
import { ENTITY, headWords, type Query, type Read, readQuery, sameName, STOP, tokens } from './own-ask';
import { roleOf, type Table } from './own-table';

/* Requests about the places of the user and what happens around them. Words only: nothing is asked of the network here. */

/** What the weather has to be, as the forecast tells it. */
export interface Sky {
  of: 'below' | 'above' | 'gusts' | 'rain' | 'snow';
  /** °C, m/s or mm. */
  than: number;
}
export interface Ask {
  is: 'near' | 'threat' | 'closest';
  hazards: Hazard[];
  sky: Sky | null;
  /** 0: from now for a day; 1 is tomorrow. */
  day: number;
  /** As it was said; without it the usual distance of each hazard. */
  km: number | null;
  /** Only what lies in the wind of a storm or on its way. */
  zone: boolean;
  /** How far back, days. */
  days: number | null;
  /** The least magnitude. */
  magnitude: number | null;
  /** For `closest`: to what, and how many. */
  place: string;
  n: number;
  /** Which of the own things were named: a table wins unless they say so. */
  of: 'any' | 'places' | 'layers';
  /** What is left for the columns of the table. */
  rest: string;
}

const W = '\\p{L}';
const word = (s: string, flags = 'iu') => new RegExp(`(?<!${W})(?:${s})(?!${W})`, flags);
const starts = (s: string) => new RegExp(`(?<!${W})(?:${s})${W}*`, 'giu');

export const HAZARD_WORDS: readonly [Hazard, RegExp][] = [
  ['quakes', starts('землетряс|подземн\\S* толчк|толчк|сейсм|жер сілкін|зілзала|earthquake|quake|tremor|seismic')],
  ['fires', starts('пожар|возгоран|огонь|огня|огнем|горит|горят|өрт|fires?(?!\\p{L})|wildfire|burning')],
  ['storms', starts('ураган|тайфун|циклон|шторм|дауыл|hurricane|typhoon|cyclone|storm')],
  ['volcanoes', starts('вулкан|извержен|жанартау|volcan|eruption')],
  ['air', starts('смог|(?:грязн\\S*|плох\\S*) воздух|воздух|ауа сапас|smog|air quality|(?:bad|dirty) air|pollution')],
];
export const THREAT = starts('под угроз|в опасност|угрож|угроз|рискова|риск|опасн|қауіп|threat|in danger|danger|at risk|risk|unsafe');
export const MINE = word('мо(?:и|их|им|ими|й|я|е|его|ей|ем|ему|ю)|наш(?:и|их|им|ими|а|е|его|ей|ем|ему|у)?|менің|біздің|my|our|mine|ours');
/** "Филиалдарыма": whose they are stands in the ending. */
const MINE_KK = /(?:лар|лер|дар|дер|тар|тер)ы?і?м(?:ыз|із)?(?:а|е|ның|нің|ды|ді|да|де|нан|нен|н[ыі]ң)?$/;
const PLACES = starts('сохран[её]нн\\S* мест|избранн\\S* мест|мо(?:и|их|им|ими) мест|мест(?:а|ам|ами|ах)?(?!\\p{L})|сақталған жер|жерлерім|(?:saved|my|favou?rite) places?');
const LAYERS = starts('(?:мо(?:и|й|их|ем|им|ему|его) |наш\\S* |сво\\S* )сло|қабат(?:ым|тарым)|my layers?');
const THINGS = starts('объект|нысан|objects?(?!\\p{L})|assets?(?!\\p{L})|sites?(?!\\p{L})');

export const KM = /(?:не\s+дальше|не\s+далее|ближе|в\s+радиусе|в\s+пределах|радиусом|до|within|closer\s+than|less\s+than|in\s+a\s+radius\s+of|радиусында)?\s*(\d+(?:[.,]\d+)?)\s*[- ]?\s*(?:км|километр\p{L}*|km|kilomet\p{L}*|шақырым\p{L}*)(?:\s*(?:-?\s*(?:ден|дан|тен|тан|нен|нан)\s+(?:жақын|аз|кем)\p{L}*|радиус\p{L}*|қашықтық\p{L}*|or\s+closer|и\s+ближе|маңында\p{L}*))?(?!\p{L})/iu;
export const NEAR = starts('ближе|рядом|около|возле|вблизи|недалеко|близко|поблизости|вокруг|в радиусе|не дальше|жақын|жанынд|жанындағы|маңынд|айналасынд|near|nearby|close to|closer|around|next to|within');
export const ZONE = starts('в зон\\p{L}*|попада|попал|накро|накры|затрон|затраг|заден|на пути|под ударом|аймағынд|аймағында|жолынд|in the (?:zone|path|way)|affected by|affected|hit by|in the wind of|under');
const CLOSEST = starts('ближе всего|ближайш|самы\\p{L}+ близк|ең жақын|closest|nearest');
const OTHER = /отч[её]т|(?<!\p{L})pdf|(?<!\p{L})report|маршрут|доехать|проехать|добраться|(?<!\p{L})route|directions|экскурси|(?<!\p{L})есеп(?!те)|сравни|салыстыр|compare|сводк/iu;
/** Leave it to a reader that watches. */
export const WATCHING = /следи|следить|наблюда|присматрив|отслежива|сообщ|предупре|уведом|оповещ|бақыла|хабарла|ескерт|(?<!\p{L})(?:watch|monitor|notify|alert|warn|let me know|tell me (?:if|when)|keep an eye)/iu;

const DAYS: readonly [number, RegExp][] = [
  [2, starts('послезавтра|бүрсігүн|day after tomorrow')],
  [1, starts('завтра|ертең|tomorrow')],
  [0, starts('сегодня|сейчас|теперь|бүгін|қазір|today|now(?!\\p{L})|tonight')],
];
const BACK: readonly [number, RegExp][] = [
  [1, starts('за (?:последни[ей] )?(?:сутки|день|24 часа)|за последние сутки|соңғы тәулік|тәулік|last 24 hours|in the last day|past day')],
  [7, starts('за (?:последнюю )?неделю|на этой неделе|апта|(?:this|last|past) week')],
  [30, starts('за (?:последний )?месяц|(?:бір |соңғы )?ай ішінде|(?:this|last|past) month')],
];

export const DAY_WORDS = DAYS.map(([, r]) => r);
export const BACK_WORDS = BACK.map(([, r]) => r);

const NUMBER = '([-\u2212]?\\s?\\d+(?:[.,]\\d+)?)';
/** Words that may stand between a kind of weather and its number. */
const JOIN = '(?:\\s+(?:будет|станет|порывы|порывами|до|от|в|ниже|выше|сильнее|больше|более|холоднее|жарче|сильней|минус|плюс|чем|is|will|be|of|than|below|above|under|over|stronger|colder|hotter|more|reach\\p{L}*|болады))*\\s*';
const DEGREES = '\\s*(?:°\\s*[CС]?|градус\\p{L}*|degrees?|celsius|\\p{L}*дан|\\p{L}*тен|\\p{L}*тан|\\p{L}*ден)?';
const [COLD, HEAT, WARMTH, WIND, RAIN, SNOW] = ['мороз|холод|стуж|заморозк|аяз|суық|frost|freez|cold', 'жар(?:а|ы|е|у|ко|кая|че)|зно[йя]|теплее|ыстық|жылырақ|heat|hot|warmer', 'температур|temperature', 'ветер|ветр|порыв|жел(?!\\p{L}*зн|\\p{L}*т)|wind|gust', 'дожд|ливн|ливень|осадк|жаңбыр|жауын|нөсер|rain|downpour', 'снег|снеж|метел|буран|қар(?!\\p{L}*[ғжт])|боран|snow|blizzard'];
const sky = (what: string) => new RegExp(`(?<!${W})(?:${what})${W}*(?:${JOIN}${NUMBER}${DEGREES})?(?:\\s*(?:м/с|m/s|мм|mm|км/ч|km/h))?(?:-?(?:тан|тен|дан|ден|нан|нен))?(?:\\s*(?:төмен|жоғары|артық|асатын|көп|салқын|суық|күшті|или ниже|или выше|и ниже|и выше))?`, 'iu');

/** The words of the weather with their number, and what is left without them. */
export function readSky(text: string): { sky: Sky; rest: string } | null {
  const take = (what: string, make: (v: number | null, whole: string) => Sky | null) => {
    const m = sky(what).exec(text);
    if (!m) return null;
    const v = m[1] === undefined ? null : Number(m[1].replace(/\s/g, '').replace('\u2212', '-').replace(',', '.'));
    const made = make(v !== null && /минус/i.test(m[0]) ? -Math.abs(v) : v, m[0].toLowerCase());
    return made && { sky: made, rest: `${text.slice(0, m.index)} ${text.slice(m.index + m[0].length)}` };
  };
  return (
    take(WIND, (v, s) => ({ of: 'gusts', than: v === null ? 17 : /км\/ч|km\/h/.test(s) ? Math.abs(v) / 3.6 : Math.abs(v) })) ??
    // "Мороз сильнее 25" is colder than −25.
    // "Colder than 10" has the sign that was said.
    take(COLD, (v, s) => ({ of: 'below', than: v === null ? 0 : /холоднее|colder/.test(s) && !/мороз|frost/.test(s) ? v : -Math.abs(v) })) ??
    take(HEAT, (v) => ({ of: 'above', than: v ?? 30 })) ??
    take(WARMTH, (v, s) => (v === null ? null : { of: /выше|больше|более|жарче|above|over|жоғары|артық|асатын/.test(s) ? 'above' : 'below', than: v })) ??
    take(SNOW, (v) => ({ of: 'snow', than: v === null ? 0.3 : Math.abs(v) })) ??
    take(RAIN, (v) => ({ of: 'rain', than: v === null ? 0.3 : Math.abs(v) }))
  );
}

const has = (r: RegExp, s: string) => ((r.lastIndex = 0), r.test(s));
const strip = (s: string, ...of: RegExp[]) => of.reduce((t, r) => t.replace(r, ' '), s);
/** Small words that name nothing and are not in the list of the tables. */
export const SMALL = /^(?:ли|будет|будут|есть|был|была|были|случил\p{L}*|произошл\p{L}*|происход\p{L}*|находят?ся|стоят?|ма|ме|ба|бе|па|пе|болады|болған|болып|тұрған|жатқан|any|some|that|will|be|is|are|happened|happening|there|has|had|have|been|своих|свои|свой|всего|самый|самая|ближе|кто|какому|қайсы|қайсысы|тұр|жерде|жердегі|сильн\p{L}*|активн\p{L}*|действующ\p{L}*|крупн\p{L}*|большо\p{L}*|күшті|strong|active|big)$/u;

export interface Have {
  table: Table | null;
  /** Saved places or own layers. */
  places: boolean;
}
/** `null`: this is not about places of the user. */
export function readAsk(text: string, have: Have): Ask | null {
  const plain = text.replace(/\u2212/g, '-').replace(/ё/g, 'е').replace(/[?!«»"“”]/g, ' ').replace(/^\s*point out\b/i, 'show');
  if (OTHER.test(plain) || WATCHING.test(plain)) return null;
  const words = tokens(plain);
  const { table } = have;
  const heads = table ? headWords(table) : [];
  const nameHead = table ? heads[roleOf(table, 'name')] : undefined;
  const isThing = (w: string) => ENTITY.test(w) || !!nameHead?.some((h) => sameName(w, h));
  const mine = has(MINE, plain) || words.some((t) => t.w.length > 6 && MINE_KK.test(t.w));
  const of: Ask['of'] = has(PLACES, plain) && (mine || /сохран|избран|сақталған|saved|favou?rite/i.test(plain)) ? 'places' : has(LAYERS, plain) ? 'layers' : 'any';
  const thing = of !== 'any' || words.some((t) => !t.num && isThing(t.w)) || (mine && has(THINGS, plain));

  let rest = plain;
  const day = DAYS.find(([, r]) => has(r, plain))?.[0] ?? 0;
  const dated = DAYS.some(([, r]) => has(r, plain));
  /** A word that names a column is about the column. */
  const inTable = (r: RegExp) => !!table && words.some((t) => !t.num && ((r.lastIndex = 0), r.test(t.w)) && heads.some((hs, i) => i !== roleOf(table, 'name') && hs.some((h) => sameName(t.w, h))));

  const hazards = HAZARD_WORDS.filter(([, r]) => has(r, plain) && (!inTable(r) || has(NEAR, plain) || has(ZONE, plain))).map(([h]) => h);
  const threat = has(THREAT, plain) && !inTable(THREAT);
  const far = KM.exec(plain);
  const km = far ? Number(far[1]!.replace(',', '.')) : null;

  if (!hazards.length && has(CLOSEST, plain) && thing) {
    const n = words.find((t) => t.num && Number.isInteger(t.num.value) && t.num.value > 0 && t.num.value <= 50)?.num?.value;
    const place = placeOf(strip(plain, CLOSEST, MINE, starts('какой|какая|какое|какие|каких|который|которая|which|what|қай|қайсы|қайсысы|покажи|найди|find|show|көрсет|тап')), isThing);
    // Whose shops are meant when there is no table? Then the map knows better.
    if (!place || (!table && !mine && of === 'any')) return null;
    return { is: 'closest', hazards: [], sky: null, day: 0, km: null, zone: false, days: null, magnitude: null, place: place.name, n: n ?? 1, of, rest: place.rest };
  }

  // After a dot or a comma in "магнитудой 4,5" there is a number as well.
  const m = /(?:магнитуд\p{L}*|магнитуда\p{L}*|magnitude|баллов|(?<!\p{L})[mм])\s*(?:от|выше|больше|сильнее|более|above|over|of|from)?\s*(\d(?:[.,]\d)?)|сильнее\s+(\d(?:[.,]\d)?)(?!\s*(?:м\/с|град|°|\d))/iu.exec(plain);
  const magnitude = hazards.includes('quakes') && m ? Number((m[1] ?? m[2])!.replace(',', '.')) : null;
  if (magnitude !== null) rest = rest.replace(m![0], ' ');

  let weather: Sky | null = null;
  if (!hazards.length || dated) {
    const s = readSky(rest);
    const said = s && [COLD, HEAT, WARMTH, WIND, RAIN, SNOW].some((x) => inTable(new RegExp(`^(?:${x})`, 'iu')));
    if (s && (!said || dated)) [weather, rest] = [s.sky, s.rest];
  }
  if (!hazards.length && !weather && !threat) return null;
  // "Где землетрясение ближе 300 км?": from whom, if not from the user.
  const where = /(?<!\p{L})(?:где|қайда|қай жерде|where)(?!\p{L})/iu.test(plain);
  const said = km !== null || (weather !== null && (dated || /\d/.test(plain)) && !/(?<!\p{L})(?:сам(?:ый|ая|ое|ые)|ең|most|coldest|hottest|strongest)(?!\p{L})/iu.test(plain));
  if (!thing && !((table || (have.places && km !== null) || mine) && where && said)) return null;

  rest = strip(rest, ...(hazards.length ? HAZARD_WORDS.map(([, r]) => r) : []), KM, ZONE, NEAR, THREAT, ...DAYS.map(([, r]) => r), ...BACK.map(([, r]) => r), PLACES, LAYERS, MINE, /(?<!\p{L})(?:скольк|қанша|how many)\p{L}*/giu);
  rest = rest.split(/[\s,;:]+/).filter((w) => w && !SMALL.test(w.toLowerCase()) && !(MINE_KK.test(w.toLowerCase()) && w.length > 6)).join(' ');
  const left = tokens(rest).filter((t) => t.num || (!STOP.has(t.w) && !isThing(t.w) && !has(THINGS, t.w)));
  // A place is named, so it is a question about that place.
  if (!thing && left.length) return null;
  return {
    is: threat && !hazards.length && !weather ? 'threat' : 'near',
    hazards, sky: weather, day, km, magnitude,
    zone: hazards.includes('storms') && has(ZONE, plain) && km === null,
    days: hazards.length ? (BACK.find(([, r]) => has(r, plain))?.[0] ?? null) : null,
    place: '', n: 1, of,
    rest: left.length ? rest : '',
  };
}

/** What follows "к", "to", or stands in Kazakh with the ending of a direction. */
function placeOf(text: string, isThing: (w: string) => boolean): { name: string; rest: string } | null {
  const cut = (m: RegExpExecArray, name: string) => {
    // The conditions of a table begin after the name.
    const [kept] = name.split(/\s+(?=(?:с|со|где|у|with|where|having)\s)/iu);
    return { name: kept!.trim(), rest: `${text.slice(0, m.index)} ${name.slice(kept!.length)} ${text.slice(m.index + m[0].length)}`.trim() };
  };
  const to = /(?<!\p{L})(?:к|ко|от|to|from)\s+(?:город\p{L}*\s+|the\s+city\s+of\s+)?(\p{L}[\p{L}\s.'’-]*)/iu.exec(text);
  if (to) return cut(to, to[1]!);
  const kk = /(\p{Lu}[\p{L}'’-]*(?:\s\p{Lu}[\p{L}'’-]*)??)(?:ға|ге|қа|ке|на|не)(?!\p{L})/u.exec(text);
  if (kk && !isThing(kk[0]!.toLowerCase())) return { name: kk[1]!, rest: text.replace(kk[0]!, ' ') };
  return null;
}

/** The part of a request that is about columns, as the reader of tables understands it; `null`: there is none. */
export function readColumns(rest: string, table: Table, picked: ReadonlyMap<string, number>): Exclude<Read, null> | null {
  if (!rest) return null;
  // The word makes the reader sure that a table is meant: what it does not know it then says, instead of leaving it out.
  const read = readQuery(`объекты ${rest}`, table, picked);
  return read ?? { lacks: 'value', word: rest };
}
export type { Query };
