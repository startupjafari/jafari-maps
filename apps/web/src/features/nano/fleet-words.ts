/* Words about the vehicles of the organization: its own trackers, never people. */

export type Span = 'today' | 'yesterday' | 'week' | 'month';
export type FleetAsk =
  | { kind: 'where' }
  | { kind: 'near'; to: string | null }
  | { kind: 'track'; span: Span }
  | { kind: 'report'; span: Span }
  | { kind: 'visits'; place: string; metres: number | null; span: Span }
  | { kind: 'watch'; place: string; metres: number | null }
  | { kind: 'off'; live: boolean; span: Span }
  | { kind: 'link'; to: string; hours: number | null }
  | { kind: 'links' }
  | { kind: 'late'; minutes: number };

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}\\p{N}])';
const any = (s: string) => new RegExp(`${L}(?:${s})${R}`, 'iu');

const RU = 'машин\\p{L}*|автомобил\\p{L}*|грузовик\\p{L}*|фургон\\p{L}*|фур(?:а|ы|у|е|ой)?|газел\\p{L}*|транспорт\\p{L}*|автопарк\\p{L}*|спецтехник\\p{L}*|трекер\\p{L}*|самосвал\\p{L}*|бус(?:ик)?\\p{L}{0,2}';
// Not "көлікпен", by car: that is how somebody goes.
const KK = 'көлі[кг](?!пен)\\p{L}*|машина(?!мен)\\p{L}*|жүк\\s+көлі[кг](?!імен)\\p{L}*|автопарк\\p{L}*|фургон\\p{L}*|трекер\\p{L}*';
const EN = 'cars?|vehicles?|vans?|trucks?|lorr(?:y|ies)|fleet|trackers?';
const VEH = `(?:${RU}|${KK}|${EN})`;
/** Own ones: "where to buy a car" is not about them. */
const OUR = '(?:мо[йяюией]\\p{L}{0,2}|наш\\p{L}{0,3}|вс[еяё]\\p{L}{0,2}|кажд\\p{L}*|my|our|all(?:\\s+(?:my|our|the))?|the|каждая|менің|біздің|барлық)';

const WHERE = [
  any(`где\\s+(?:сейчас\\s+)?(?:находи?тся\\s+|находятся\\s+|едет\\s+|едут\\s+|стоит\\s+|стоят\\s+)?(?:сейчас\\s+)?(?:${OUR}\\s+)*(?:${RU})`),
  any(`(?:покажи|показать|отобрази|выведи)\\s+(?:мне\\s+)?(?:где\\s+)?(?:${OUR}\\s+)+(?:${RU})(?:\\s+(?:на\\s+карте|сейчас))?`),
  any(`(?:(?:${KK})\\s+(?:(?:қазір|\\p{L}+-?\\d*)\\s+)?(?:қайда|қай\\s+жерде)|(?:қазір\\s+)?(?:${KK})\\s+(?:картада\\s+)?көрсет\\p{L}*)`),
  any(`where\\s+(?:is|are|['’]s)\\s+(?:(?:my|our|all|the)\\s+)*(?:${EN})|show\\s+(?:me\\s+)?(?:(?:my|our|all\\s+my|all\\s+our)\\s+)(?:${EN})`),
];
const NEAR = [
  any(`(?:какая|какой|чья|которая)\\s+(?:из\\s+)?(?:${OUR}\\s+)*(?:${RU})\\s+(?:сейчас\\s+)?(?:ближе|ближайш\\p{L}*|быстрее\\s+(?:доедет|приедет|будет))|(?:ближайш\\p{L}+)\\s+(?:свободн\\p{L}+\\s+)?(?:${OUR}\\s+)?(?:${RU})\\s+(?:к|для)`),
  any(`(?:қай|қандай)\\s+(?:${KK})\\s+(?:.*\\s)?(?:жақын\\p{L}*|тезірек\\s+\\p{L}+)`),
  any(`(?:which|what)\\s+(?:of\\s+)?(?:(?:my|our)\\s+)?(?:${EN})\\s+(?:is\\s+)?(?:(?:the\\s+)?(?:nearest|closest)|closer|nearer)|(?:nearest|closest)\\s+(?:of\\s+(?:my|our)\\s+)?(?:${EN})\\s+to`),
];
const REPORT = [
  any(`(?:отч[её]т\\p{L}*|сводк\\p{L}*)\\s+(?:по|о|об|про)\\s+(?:${OUR}\\s+)*(?:${RU}|пробег\\p{L}*)|пробег\\p{L}*\\s+(?:${OUR}\\s+)*(?:${RU})|(?:какой|покажи|посчитай)\\s+(?:.*\\s)?пробег|сколько\\s+(?:километров\\s+|км\\s+)?(?:за\\s+\\p{L}+\\s+)?(?:проехал\\p{L}*|наездил\\p{L}*|намотал\\p{L}*|простоял\\p{L}*|стоял\\p{L}*)\\s+(?:.*\\s)?(?:${RU})|(?:стоянки|простои|простой)\\s+(?:${OUR}\\s+)*(?:${RU})`),
  any(`(?:${KK})\\s+(?:.*\\s)?(?:есеб\\p{L}*|жүріс\\p{L}*|тұрақ\\p{L}*)|(?:${KK})\\s+(?:.*\\s)?қанша\\s+(?:км|километр|шақырым|жол)`),
  any(`(?:mileage|fleet|driving|vehicles?|cars?|trucks?)\\s+report|report\\s+(?:on|for|of|about)\\s+(?:(?:my|our|the|all)\\s+)*(?:${EN})|mileage\\s+of\\s+(?:(?:my|our|the|all)\\s+)*(?:${EN})|how\\s+(?:far|much|long|many\\s+(?:km|kilomet(?:er|re)s|miles))\\s+(?:did|has|have)\\s+(?:.*\\s)?(?:${EN})\\s+(?:.*\\s)?(?:drive|driven|gone?|stand|stood)`),
];
const TRACK = [
  any(`где\\s+(?:.*\\s)?(?:был[аио]?|ездил[аио]?|побывал[аио]?)\\s+(?:.*\\s)?(?:${RU})|где\\s+(?:.*\\s)?(?:${RU})\\s+(?:.*\\s)?(?:был[аио]?|ездил[аио]?|побывал[аио]?)|(?:путь|трек|маршрут|поездк\\p{L}*|история)\\s+(?:${OUR}\\s+)*(?:${RU})|(?:повтори|проиграй|покажи)\\s+(?:.*\\s)?(?:как\\s+ездил\\p{L}*|(?:путь|трек|поездк\\p{L}*))\\s+(?:.*\\s)?(?:${RU})|куда\\s+(?:.*\\s)?ездил[аио]?\\s+(?:.*\\s)?(?:${RU})`),
  any(`(?:${KK})\\s+(?:.*\\s)?(?:қайда|қай\\s+жерде)\\s+бол\\p{L}*|(?:${KK})\\s+(?:.*\\s)?(?:жүрген\\s+)?жолын\\s+көрсет\\p{L}*`),
  any(`where\\s+(?:was|were|has|have|did)\\s+(?:.*\\s)?(?:${EN})|(?:track|trip|route|path|history)\\s+of\\s+(?:(?:my|our|the)\\s+)*(?:${EN})|replay\\s+(?:.*\\s)?(?:${EN})`),
];
const COME = '(?:въе(?:зжа|ха|д)\\p{L}*|заезжа\\p{L}*|заеха\\p{L}*|заед\\p{L}*|приезжа\\p{L}*|приеха\\p{L}*|приед\\p{L}*|выезжа\\p{L}*|выеха\\p{L}*|выед\\p{L}*|покин\\p{L}*|вош\\p{L}*|посеща\\p{L}*)';
const COME_KK = '(?:кірген\\p{L}*|кірді|кірсе|кіргенде|шыққан\\p{L}*|шықты|шықса|келген\\p{L}*|келсе|келгенде)';
const COME_EN = '(?:enter(?:s|ed)?|leaves?|left|come|comes|came|arrives?|arrived|visit(?:s|ed)?|reach(?:es|ed)?)';
const ALERT = any('сообщи\\p{L}*|предупреди\\p{L}*|дай\\s+знать|уведом\\p{L}*|скажи,?\\s+когда|следи\\p{L}*|хабарла\\p{L}*|ескерт\\p{L}*|айт\\p{L}*|бақыла\\p{L}*|tell\\s+me|let\\s+me\\s+know|alert\\s+me|notify\\s+me|warn\\s+me|watch');
const ANY = new RegExp(`${L}${VEH}${R}`, 'iu');
const LINK = any('ссылк\\p{L}*\\s+(?:.*\\s)?(?:клиент\\p{L}*|прибыти\\p{L}*|груз\\p{L}*|доставк\\p{L}*)|(?:клиент\\p{L}*|получател\\p{L}*)\\s+(?:.*\\s)?ссылк\\p{L}*|(?:клиентке|клиентіме|келу\\s+туралы)\\s+(?:.*\\s)?сілтеме\\p{L}*|сілтеме\\p{L}*\\s+(?:.*\\s)?(?:клиент\\p{L}*|келу\\p{L}*)|(?:arrival|delivery|tracking|customer)\\s+link|link\\s+(?:.*\\s)?(?:customer|client|arrival|delivery)');
const LINKS = any('(?:мои|какие|все|действующие|покажи|отзови|отмени|удали)\\s+(?:.*\\s)?ссылки(?:\\s+(?:для\\s+клиент\\p{L}*|о\\s+прибытии))?|(?:келу\\s+туралы\\s+)?сілтемелер\\p{L}*\\s+(?:көрсет|қайтар|жой)\\p{L}*|(?:my|active|all|revoke|show)\\s+(?:.*\\s)?(?:arrival|delivery|customer|tracking)\\s+links');

function spanOf(text: string): Span {
  if (any('вчера|вчерашн\\p{L}*|кеше|кешегі|yesterday(?:[\'’]s)?').test(text)) return 'yesterday';
  if (any('недел\\p{L}*|7\\s+дней|апта\\p{L}*|weekly|(?:last\\s+|this\\s+|a\\s+)?week').test(text)) return 'week';
  if (any('месяц\\p{L}*|30\\s+дней|ай(?:да|лық|ы)?|monthly|(?:last\\s+|this\\s+|a\\s+)?month').test(text)) return 'month';
  return 'today';
}
const metresOf = (text: string): number | null => {
  const m = /(\d+(?:[.,]\d+)?)\s*(км|километр\p{L}*|шақырым\p{L}*|km|м|метр\p{L}*|m|met(?:er|re)s?)(?![\p{L}\p{N}])/iu.exec(text);
  return m ? Number(m[1]!.replace(',', '.')) * (/^(?:к|ш|km)/i.test(m[2]!) ? 1000 : 1) : null;
};
const TAIL = `(?=\\s*(?:[,;.?!]|$)|\\s(?:вчера|сегодня|за|кеше|бүгін|yesterday|today|last|this|на\\s+\\d+|для|for|в\\s+радиусе|радиус\\p{L}*|within|и|and)(?![\\p{L}]))`;
/** The place after its little word: "к клиенту на Абая 10", "из зоны Талгар", "to Abay 10". */
function placeIn(text: string, before: string): string | null {
  const s = text.replace(/\u00A0/g, ' ').replace(/\s+/g, ' ');
  const m = new RegExp(`${L}(?:${before})\\s+(?:(?:зон[ауеы]|зоны|город[ау]?|район[ау]?|точк[еиу]|адрес[ау]?|склад[ауе]?(?=\\s+[\\p{Lu}\\d])|the|zone|area|of|клиент\\p{L}*|заказчик\\p{L}*|получател\\p{L}*|client|customer|at|in|on|на|в|по|адресу)\\s+)*((?!сколько|what)[\\p{L}\\p{N}][^,;?!]*?)${TAIL}`, 'iu').exec(s);
  const name = m?.[1]?.replace(/\s+(?:сейчас|now|қазір)$/iu, '').trim();
  return name && !new RegExp(`^(?:${VEH}|клиент\\p{L}*|customer|client|зон\\p{L}*|маршрут\\p{L}*|пути|ней|нему|мне|me|us)$`, 'iu').test(name) ? name : null;
}
/** "Абай 10-ға", "Талғарға" */
const placeKk = (text: string, end: string) => new RegExp(`((?:[\\p{Lu}][\\p{L}’'-]*\\s?)+(?:\\d+\\p{L}?)?)-?(?:${end})(?![\\p{L}\\p{N}])`, 'u').exec(text)?.[1]?.trim() ?? null;

/** `round`: a round of many places stands on the map, and a delay is of it. */
export function readFleetText(text: string, round: boolean): FleetAsk | null {
  const s = text.replace(/\u00A0/g, ' ');
  if (LINKS.test(s)) return { kind: 'links' };
  if (LINK.test(s)) {
    const to = placeIn(s, 'в|во|до|к|ко|на|to|for|at') ?? placeKk(s, 'ға|ге|қа|ке|на|не');
    const h = /(?:на|for)\s+(\d{1,2})\s*(?:час|ч(?!\p{L})|hours?|h(?!\p{L}))|(\d{1,2})\s*сағат/iu.exec(s);
    return to || ANY.test(s) ? { kind: 'link', to: to ?? '', hours: h ? Number(h[1] ?? h[2]) : null } : null;
  }
  if (round) {
    const m = /(?:задерж\p{L}*|опазды?ва\p{L}*|опозда\p{L}*|отста\p{L}*|сдвин\p{L}*|кешік\p{L}*|кешіг\p{L}*|delay\p{L}*|late|behind)/iu.exec(s) && /(?:(\d+(?:[.,]\d+)?)\s*(мин|час|ч(?!\p{L})|min|hour|h(?!\p{L})|сағат)|(полчаса|жарты сағат|half an hour)|(час(?!\p{L})|an hour|бір сағат))/iu.exec(s);
    if (m) return { kind: 'late', minutes: m[3] ? 30 : m[4] ? 60 : Math.round(Number(m[1]!.replace(',', '.')) * (/^(?:ч|h|с)/i.test(m[2]!) ? 60 : 1)) };
  }
  if (!ANY.test(s)) return null;
  const span = spanOf(s);
  if (/(?:отклон\p{L}*|сошл[аио]|сош[её]л|съехал\p{L}*|ушл[аио])\s+(?:.*\s)?(?:маршрут|пути|курс)|(?:маршрут|пут[ьи])\p{L}*\s+(?:.*\s)?отклон|(?:бағыт|маршрут|жол)\p{L}*\s+(?:.*\s)?(?:ауытқ|шығып)\p{L}*|(?:left|leaves?|off|deviat\p{L}*\s+from)\s+(?:the\s+|its\s+)?(?:route|course)/iu.test(s))
    return { kind: 'off', live: ALERT.test(s), span };
  if (new RegExp(`${L}(?:${COME}|${COME_KK}|${COME_EN})${R}`, 'iu').test(s) && (ALERT.test(s) || any('когда|во\\s+сколько|сколько\\s+раз|қашан|неше\\s+рет|when|what\\s+time|how\\s+often|въезды|выезды').test(s))) {
    const place = placeIn(s, 'в|во|из|на|с|к|enters?|entered|leaves?|left|to|at|in|visit(?:s|ed)?|reach(?:es|ed)?|came\\s+to') ?? placeKk(s, 'ға|ге|қа|ке|на|не|дан|ден|тан|тен|нан|нен');
    if (place) return ALERT.test(s) ? { kind: 'watch', place, metres: metresOf(s) } : { kind: 'visits', place, metres: metresOf(s), span };
  }
  if (NEAR.some((r) => r.test(s))) return { kind: 'near', to: placeIn(s, 'к|ко|для|до|to|for') ?? placeKk(s, 'ға|ге|қа|ке|на|не') };
  if (REPORT.some((r) => r.test(s))) return { kind: 'report', span };
  if (TRACK.some((r) => r.test(s))) return { kind: 'track', span };
  return WHERE.some((r) => r.test(s)) ? { kind: 'where' } : null;
}

// -------------------------------------------------- a round of several cars --

export interface FleetRound {
  /** The words without what is about the vehicles: they are read as those of one round. */
  rest: string;
  vehicles: number;
  capacity: number | null;
  /** What stood in brackets after a place: when it is awaited and how much goes there. */
  marks: readonly { before: string; window: Window | null; load: number | null }[];
}
/** Minutes of the day. */
export interface Window {
  from: number;
  to: number;
}
const HOW: readonly [string, number][] = [['двумя|двух|две|two|екі', 2], ['тремя|тр[её]х|три|three|үш', 3], ['четырьмя|четыр[её]х|четыре|four|төрт', 4], ['пятью|пяти|пять|five|бес', 5]];
/** "Объедь эти точки двумя машинами, по 10 заказов в каждой", "Талгар (10–12, 5 мест)"; `null`: a round like any other. */
export function readCars(text: string): FleetRound | null {
  const marks: { before: string; window: Window | null; load: number | null }[] = [];
  let rest = text.replace(/\u00A0/g, ' ').replace(/([^,;()]*)\(([^()]*\d[^()]*)\)/g, (all, before: string, inside: string) => {
    const mark = readMark(inside);
    if (!mark.window && mark.load === null) return all;
    marks.push({ before: before.trim(), ...mark });
    return before;
  });
  const count = `(\\d{1,2}|${HOW.map(([w]) => w).join('|')})`;
  const m = new RegExp(`${L}(?:на\\s+|with\\s+|by\\s+|using\\s+|между\\s+|в\\s+)?${count}\\s+(?:машин\\p{L}*|автомобил\\p{L}*|курьер\\p{L}*|фургон\\p{L}*|грузовик\\p{L}*|экипаж\\p{L}*|көлікпен|машинамен|cars|vans|vehicles|trucks|couriers|drivers)${R}`, 'iu').exec(rest);
  const vehicles = !m ? 1 : /^\d/.test(m[1]!) ? Number(m[1]) : HOW.find(([w]) => new RegExp(`^(?:${w})$`, 'iu').test(m[1]!))![1];
  if (vehicles > 10 || (vehicles < 2 && !marks.length)) return null;
  if (m) rest = `${rest.slice(0, m.index)} ${rest.slice(m.index + m[0].length)}`;
  const c = new RegExp(`(?:вместимост\\p{L}*|грузоподъ[её]мност\\p{L}*|сыйымдылы\\p{L}*|capacity)\\s*(?:по|до|of|—|-|:)?\\s*(\\d+(?:[.,]\\d+)?)(?:\\s*(?:кг|т|kg|мест\\p{L}*|коробок))?(?:\\s+(?:каждая|каждой|each))?|(?:по|не\\s+больше|до|up\\s+to|max)\\s+(\\d+)\\s+(?:заказ\\p{L}*|мест|точек|коробок|orders|stops|boxes|places)\\s+(?:на|в|per|each|for\\s+each)\\s*(?:кажд\\p{L}*\\s*)?(?:машин\\p{L}*|car|van|vehicle)?`, 'iu').exec(rest);
  if (c) rest = `${rest.slice(0, c.index)} , ${rest.slice(c.index + c[0].length)}`;
  return { rest: rest.replace(/\s+/g, ' ').replace(/[\s,]+$/, '').trim(), vehicles, capacity: c ? Number((c[1] ?? c[2])!.replace(',', '.')) : null, marks };
}
const CLOCK = '(\\d{1,2})(?::(\\d{2}))?';
export function readWindow(s: string): Window | null {
  const span = new RegExp(`${CLOCK}\\s*(?:до|to|-|–|—)\\s*${CLOCK}`, 'iu').exec(s);
  const min = (h: string, m?: string) => Number(h) * 60 + Number(m ?? 0);
  if (span) {
    const [from, to] = [min(span[1]!, span[2]), min(span[3]!, span[4])];
    return from < to && to <= 1440 ? { from, to } : null;
  }
  // "До 12", "после 14:00"
  const one = new RegExp(`(?:(до|к|by|before|until)|(после|с|after|from))\\s+${CLOCK}`, 'iu').exec(s) ?? new RegExp(`${CLOCK}\\s*-?\\s*(?:(?:ға|ге|қа|ке)\\s+(дейін)|(?:дан|ден|тан|тен|нан|нен)\\s+(кейін))`, 'iu').exec(s);
  if (!one) return null;
  const kk = /^\d/.test(one[0]);
  const at = kk ? min(one[1]!, one[2]) : min(one[3]!, one[4]);
  if (at > 1440) return null;
  return (kk ? one[3] : one[1]) ? { from: 0, to: at } : { from: at, to: 1440 };
}
/** "10–12, 5 мест" */
export function readMark(s: string): { window: Window | null; load: number | null } {
  const window = readWindow(s);
  const left = window ? s.replace(new RegExp(`(?:(?:с|до|к|после|by|before|until|after|from)\\s+)?${CLOCK}(?:\\s*(?:до|to|-|–|—)\\s*${CLOCK})?`, 'iu'), ' ') : s;
  const n = /\d+(?:[.,]\d+)?/.exec(left);
  return { window, load: n && (window || /мест|кор|заказ|шт|кг|т(?!\p{L})|орын|дана|box|kg|order|piece/iu.test(left)) ? Number(n[0].replace(',', '.')) : null };
}
