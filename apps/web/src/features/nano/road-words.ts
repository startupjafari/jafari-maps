import type { Avoid, Profile } from '../../lib/api';

/* Words about the way itself: on foot or by lorry, without tolls, by nine o'clock, through Talgar; how far one gets; where to meet. */

/** Of the day, minutes, and which day it is from now. */
export interface When {
  at: number;
  ahead: number | null;
}
export interface RouteAsk {
  kind: 'route';
  from: string | null;
  to: string | null;
  via: string[];
  /** `null`: nobody has said it. */
  profile: Profile | null;
  avoid: Avoid[];
  by: When | null;
  leave: When | null;
  weather: boolean;
  cost: boolean;
  /** To be led along it with the voice. */
  lead: boolean;
}
export type RoadAsk =
  | RouteAsk
  | { kind: 'zone'; from: string | null; minutes: number[]; profile: Profile | null }
  | { kind: 'meet'; names: string[]; profile: Profile | null }
  | { kind: 'fuel'; litres: number | null; price: number | null; money: string | null };

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}\\p{N}])';
const any = (s: string) => new RegExp(`${L}(?:${s})${R}`, 'iu');

const MODES: readonly [Profile, string][] = [
  ['bicycle', 'на\\s+велосипеде|на\\s+велике|велосипедом|велосипедпен|велосипед\\s+тебе\\p{L}*|by\\s+(?:bike|bicycle)|on\\s+a\\s+(?:bike|bicycle)|cycling|bike\\s+route|cycle\\s+route'],
  ['truck', '(?:на|для)\\s+(?:грузовик\\p{L}*|фур[еуы]|грузовой\\s+машин\\p{L}*|грузового\\s+\\p{L}+)|грузовиком|жүк\\s+көлігі(?:мен|не|нде)|by\\s+(?:truck|lorry)|(?:in|for)\\s+a\\s+(?:truck|lorry)|truck\\s+route'],
  ['foot', 'пешком|пешая|пеший|пешеходн\\p{L}*|пешочком|ходьбы|жаяу(?:лап)?|on\\s+foot|walking|by\\s+walking'],
  ['car', '(?:на|в)\\s+(?:машине|автомобиле|авто|тачке)|автомобилем|машиной|езды|көлікпен|машинамен|автокөлікпен|by\\s+car|driving'],
];
const WAYS = '(?:дорог\\p{L}*|трасс\\p{L}*|участк\\p{L}*|жол\\p{L}*|roads?)';
const AVOIDS: readonly [Avoid, string][] = [
  ['toll', `(?:без|избега\\p{L}*|мину\\p{L}*|в\\s+обход|объезжа\\p{L}*|не\\s+по)\\s+платн\\p{L}*(?:\\s+${WAYS})?|(?:по\\s+)?бесплатн(?:ой|ым|ая|ую|ые)\\s+${WAYS}|без\\s+(?:оплаты|платы)\\s+за\\s+(?:проезд|дорогу)|ақылы\\s+(?:жол(?:сыз|дарсыз)|(?:жолды|жолдарды)\\s+(?:айналып|қоспай)\\p{L}*(?:\\s+өт\\p{L}*)?)|тегін\\s+жол\\p{L}*|(?:avoid(?:ing)?|without|no|skip(?:ping)?)\\s+(?:the\\s+|any\\s+)?tolls?(?:\\s+roads?)?|toll[- ]free`],
  ['unpaved', `(?:без|избега\\p{L}*|мину\\p{L}*|не\\s+по)\\s+(?:грунт\\p{L}*|бездорожь\\p{L}*|просёлочн\\p{L}*|проселочн\\p{L}*|гравийн\\p{L}*)(?:\\s+${WAYS})?|(?:только\\s+)?по\\s+(?:хорошей\\s+)?(?:асфальт\\p{L}*)(?:\\s+${WAYS})?|только\\s+асфальт|(?:топырақ|қара|тас)\\s+(?:жолсыз|жолдарсыз|жолдармен\\s+емес)|(?:тек\\s+)?асфальт(?:пен|\\s+жолмен|ты\\s+жолмен)|(?:avoid(?:ing)?|without|no)\\s+(?:the\\s+|any\\s+)?(?:dirt|gravel|unpaved|unsealed|off-?road)(?:\\s+roads?)?|(?:only\\s+)?(?:paved|sealed|asphalt)(?:\\s+roads?)?(?:\\s+only)?`],
  ['motorway', `(?:без|избега\\p{L}*|мину\\p{L}*|не\\s+по)\\s+(?:автомагистрал\\p{L}*|магистрал\\p{L}*|шоссе|трасс\\p{L}*|автобан\\p{L}*|автострад\\p{L}*)|(?:автомагистраль|тас\\s?жол)(?:сыз|дарсыз)|(?:avoid(?:ing)?|without|no)\\s+(?:the\\s+|any\\s+)?(?:motorways?|highways?|freeways?)`],
  ['ferry', `(?:без|избега\\p{L}*|мину\\p{L}*)\\s+паром\\p{L}*|паромсыз|(?:avoid(?:ing)?|without|no)\\s+(?:the\\s+|any\\s+)?ferr(?:y|ies)`],
];

const NUMBERS: readonly [string, number][] = [
  ['час[ау]', 1], ['двух|двум', 2], ['тр[её]х|тр[её]м', 3], ['четыр[её]х|четыр[её]м', 4], ['пяти', 5], ['шести', 6], ['семи', 7], ['восьми', 8], ['девяти', 9], ['десяти', 10], ['одиннадцати', 11], ['двенадцати', 12],
];
const HALF = '(?:\\s*(утра|вечера|дня|ночи|am|pm|a\\.m\\.?|p\\.m\\.?|часов|часам|час|ч))?';
const HOUR = `(\\d{1,2})(?:[:.](\\d{2}))?${HALF}`;
/** Minutes of the day; `null`: there is no such hour. */
function hourOf(h: string, m: string | undefined, half: string | undefined, before = ''): number | null {
  let hour = Number(h);
  if ((/^(?:вечера|дня|p)/i.test(half ?? '') || /кешк|түск/iu.test(before)) && hour < 12) hour += 12;
  if (/^(?:ночи|a)/i.test(half ?? '') && hour === 12) hour = 0;
  return hour <= 24 && Number(m ?? 0) < 60 ? (hour * 60 + Number(m ?? 0)) % 1440 : null;
}

const MIN = '(?:мин(?:ут\\p{L}*)?|м|minutes?|mins?|минут\\p{L}*)';
const HRS = '(?:час\\p{L}*|ч|hours?|hrs?|h|сағат\\p{L}*)';
const LIST = '\\d+(?:[.,]\\d+)?(?:\\s*(?:,|/|и|and|және|мен)\\s*\\d+(?:[.,]\\d+)?)*';
/** "15, 30 и 45 минут", "полчаса", "1,5 часа". */
function timesIn(text: string): { minutes: number[]; rest: string } | null {
  const cut = (m: RegExpExecArray, minutes: number[]) => ({ minutes, rest: `${text.slice(0, m.index)} , ${text.slice(m.index + m[0].length)}` });
  let m = new RegExp(`${L}(?:(${LIST})[\\s-]*(?:(${MIN})|(${HRS}))(?:\\s*(\\d+)\\s*${MIN})?)${R}`, 'iu').exec(text);
  if (m) {
    const by = m[2] ? 1 : 60;
    // "1,5 часа" is one number, "15, 30" are two.
    const parts = by === 60 && /^\d[.,]5$/.test(m[1]!.trim()) ? [m[1]!] : m[1]!.split(/\s*(?:,|\/|и|and|және|мен)\s*/iu);
    const all = parts.map((x) => Math.round(Number(x.replace(',', '.')) * by));
    if (m[4]) all[all.length - 1]! += Number(m[4]);
    return all.every((x) => x > 0) ? cut(m, all) : null;
  }
  for (const [w, n] of [['полчаса|пол\\s?часа|half\\s+an\\s+hour|half\\s+hour|жарты\\s+сағат\\p{L}*', 30], ['полтора\\s+часа|an\\s+hour\\s+and\\s+a\\s+half|бір\\s+жарым\\s+сағат\\p{L}*', 90], ['час|an\\s+hour|one\\s+hour|бір\\s+сағат\\p{L}*', 60]] as const)
    if ((m = any(w).exec(text))) return cut(m, [n]);
  return null;
}

const ZONE = any(
  [
    '(?:куда|докуда|как\\s+далеко|до\\s+каких\\s+мест|где)\\s+(?:.*\\s)?(?:доед\\p{L}*|доехать|дойд\\p{L}*|дойти|добер\\p{L}*|добраться|успе\\p{L}*|добег\\p{L}*|дотян\\p{L}*|уех\\p{L}*|уйд\\p{L}*|уйти)',
    '(?:зон[ауы]\\p{L}*|област\\p{L}*|радиус\\p{L}*)\\s+(?:доступности|досягаемости|достижимости)|изохрон\\p{L}*|(?:транспортн\\p{L}*|пешеходн\\p{L}*)\\s+доступност\\p{L}*',
    '(?:қайда|қаншалықты\\s+алыс(?:қа)?|қай\\s+жерге|қай\\s+жерлерге)\\s+(?:дейін\\s+)?(?:.*\\s)?(?:жет|бар|үлгер)\\p{L}*|(?:жету|қолжетімділік)\\s+(?:аймағ|аумағ)\\p{L}*',
    '(?:how\\s+far|where)\\s+(?:can|could|will|would|do|might)\\s+(?:i|we|you|one|a\\s+(?:car|truck|van|courier))\\s+(?:get|go|drive|walk|cycle|reach|be|travel|make\\s+it)|what\\s+(?:can|could)\\s+(?:i|we)\\s+reach|isochrones?|reachab\\p{L}*|(?:drive|walk|travel)[- ]time\\s+(?:zone|area|map)',
  ].join('|'),
);
const MEET = any(
  [
    'где\\s+(?:.*\\s)?(?:встретиться|встречаться|встретимся|встретится|встречаемся|пересечься|собраться|собер[её]мся|увидеться)',
    '(?:место|точк[ау])\\s+(?:для\\s+)?(?:встречи|сбора)\\s+(?:для|между|посередине|чтобы)',
    '(?:қайда|қай\\s+жерде)\\s+(?:.*\\s)?(?:кездес|жинал|бас\\s+қос)\\p{L}*|кездесетін\\s+(?:жер|орын)\\p{L}*',
    'where\\s+(?:.*\\s)?(?:meet|gather|get\\s+together)|(?:meeting|halfway)\\s+(?:point|place|spot)\\s+(?:for|between)|meet\\s+(?:in\\s+the\\s+middle|halfway)',
  ].join('|'),
);
const WEATHER = any('(?:(?:с|и)\\s+)?погод\\p{L}*\\s+(?:по\\s+(?:пути|дороге|маршруту|трассе|ходу)|в\\s+(?:пути|дороге)|на\\s+(?:маршруте|трассе|дороге|всём\\s+пути|всем\\s+пути))|(?:по\\s+пути|в\\s+дороге|по\\s+дороге)\\s+(?:.*\\s)?погод\\p{L}*|(?:жол\\s+бойы(?:ндағы|нда)?|жолдағы|жолда|маршрут\\s+бойы\\p{L}*)\\s+(?:.*\\s)?ауа\\s?райы\\p{L}*|weather\\s+(?:along|on|during)\\s+(?:the|my|our)\\s+(?:way|route|road|trip|drive|journey)|(?:with|and)\\s+(?:the\\s+)?weather\\s+(?:along|on)\\s+(?:the\\s+)?(?:way|route|road)');
const COST = any(
  [
    'расход\\p{L}*\\s+(?:топлив\\p{L}*|бензин\\p{L}*|дизел\\p{L}*|солярк\\p{L}*|на\\s+(?:дорогу|поездку|маршрут))|сколько\\s+(?:.*\\s)?(?:бензин\\p{L}*|топлив\\p{L}*|солярк\\p{L}*|дизел\\p{L}*|литров)|(?:стоимость|цена|цену)\\s+(?:поездки|дороги|проезда|бензина|топлива|маршрута|пути)|во\\s+сколько\\s+обойд[её]тся\\s+(?:поездка|дорога|путь|бензин|топливо|доехать)|сколько\\s+(?:будет\\s+)?сто[ия]\\p{L}*\\s+(?:доехать|поездка|дорога|проезд|съездить)|(?:с|и)\\s+(?:расходом|ценой|стоимостью)(?:\\s+(?:топлива|бензина))?',
    '(?:жанармай|бензин|отын)\\p{L}*\\s+(?:.*\\s)?(?:қанша|шығын\\p{L}*|кетеді|құны)|қанша\\s+(?:.*\\s)?(?:жанармай|бензин|отын|литр)\\p{L}*|(?:жол|сапар)\\s+(?:құны|шығыны)\\p{L}*',
    'fuel\\s+(?:cost|consumption|use|price)s?|how\\s+much\\s+(?:.*\\s)?(?:fuel|petrol|gas|gasoline|diesel)|(?:cost|price)\\s+of\\s+(?:the\\s+|my\\s+)?(?:trip|drive|journey|fuel|petrol|gas)|(?:trip|journey)\\s+cost|with\\s+(?:the\\s+)?(?:fuel|cost)',
  ].join('|'),
);
const LEAD = any('(?:веди|проведи|сопроводи)\\s+(?:меня|нас)|(?:включи|нужны|хочу|запусти)\\s+(?:голосов\\p{L}*\\s+(?:подсказк\\p{L}*|навигаци\\p{L}*|навигатор\\p{L}*)|навигатор\\p{L}*|навигаци\\p{L}*)|голосов\\p{L}*\\s+(?:подсказки|навигация)\\s+(?:в\\s+пути|по\\s+(?:пути|маршруту))|(?:мені|бізді)\\s+(?:.*\\s)?(?:бастап|алып)\\s+(?:апар|бар|жүр)\\p{L}*|дауыстық\\s+(?:нұсқау|навигац|кеңес)\\p{L}*(?:\\s+қос\\p{L}*)?|(?:guide|navigate)\\s+(?:me|us)|(?:turn\\s+on|start|enable)\\s+(?:the\\s+)?(?:voice\\s+(?:guidance|navigation|directions)|navigation)');
const LEAVE_WHEN = any(
  [
    '(?:во\\s+сколько|когда|в\\s+котором\\s+часу|к\\s+какому\\s+времени)\\s+(?:.*\\s)?(?:выех\\p{L}*|выезжа\\p{L}*|выйти|выход\\p{L}*|отправ\\p{L}*|стартова\\p{L}*|поехать)',
    '(?:қашан|нешеде|сағат\\s+нешеде|неше(?:ге|де))\\s+(?:.*\\s)?(?:шығ\\p{L}*|аттан\\p{L}*|жүр\\p{L}*)',
    '(?:when|what\\s+time)\\s+(?:.*\\s)?(?:leave|set\\s+(?:off|out)|depart|start\\s+(?:driving|walking|out))',
  ].join('|'),
);
/** What is stopped at but has no name: another kind of request finds it. */
const THING = /^(?:бли\p{L}+\s+)?(?:заправ\p{L}*|азс|каф\p{L}*|магазин\p{L}*|аптек\p{L}*|туалет\p{L}*|банкомат\p{L}*|ресторан\p{L}*|столов\p{L}*|гостиниц\p{L}*|отел\p{L}*|жанармай\p{L}*|дәріхана\p{L}*|дүкен\p{L}*|(?:a\s+|the\s+)?(?:gas|petrol|filling|fuel)\s+station|(?:a\s+)?(?:cafe|shop|pharmacy|restaurant|toilet|hotel|atm))$/iu;
const TRIP = any('маршрут\\p{L}*|дорог[ауи]|путь|пути|доехать|ехать|поехать|проехать|добраться|дойти|идти|пройти|съездить|проложи\\p{L}*|жол\\p{L}*|бар\\p{L}*|жет\\p{L}*|route|directions|drive|walk|get|go|way|trip|cycle');

/** What stands round a name and is no part of it. */
const FILLER = new RegExp(
  `^(?:${[
    'как|мне|нам|я|мы|надо|нужно|нужен|хочу|хотим|можно|можешь|пожалуйста|и|а|в|во|на|по|за|с|со|к|до|из|от|то|чтобы|если|бы|сделай|построй|проложи|покажи|найди|дай|маршрут|маршрута|маршруту|дорога|дорогу|дороги|путь|пути|ехать|доехать|поехать|проехать|добраться|дойти|идти|пройти|быть|приехать|успеть|прийти|попасть|лучше|сколько|будет|времени|время|часов|часам|час|тогда|теперь|ещё|еще|только|там|туда|самый|быстрый|короткий|один|одна|другой|другая|третий|третья|друг|друзья|подруга|коллега|все|всем|всех|нас|них|было|близко|удобно|одинаково|недалеко|живёт|живет|живу|живут|находится|едет|едем|едут|наш|наша|мой|моя|какая|какой|когда|где|того|этого|чем|это',
    'маған|бізге|мен|біз|керек|өтінемін|жол|жолды|жолы|маршрутты|көрсет|көрсетші|сал|салып|бер|берші|құр|және|қалай|барамын|барамыз|барсам|болады|болса|бару|жету|жетемін|үшін|қашан|шығу|шығуым|шығамын|сағат|біреуі|екіншісі|үшіншісі|бәрімізге|бәріне|жақын|ыңғайлы|қанша|уақыт|дейін|енді|тек|болу|болуы',
    'how|what|the|to|a|an|my|our|i|we|us|me|please|make|build|show|give|plan|find|route|trip|way|directions|of|is|do|does|should|can|could|want|need|get|go|be|drive|walk|cycle|and|then|now|just|there|with|for|by|in|at|from|if|so|that|one|other|another|third|friend|friends|lives|is|are|everyone|everybody|all|close|equally|fair|long|time|does|it|take|arrive|order',
  ].join('|')})$`,
  'iu',
);
const clean = (s: string) => {
  const words = s.replace(/["«»“”?!:()]/g, ' ').split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w));
  while (words.length && FILLER.test(words[0]!)) words.shift();
  while (words.length && FILLER.test(words.at(-1)!)) words.pop();
  return words.join(' ').replace(/[.,;]+$/, '').trim();
};
const HERE = /^(?:отсюда|меня|мен(?:я|ен)?|осы\s+жер(?:ден)?|осыдан|here|my\s+(?:place|location)|me|моего\s+места|текущего\s+места)$/iu;
export const isHere = (name: string) => HERE.test(name);
const NAME = '([\\p{L}\\p{N}][^,;?!]*?)';

/** Two ends of a way in the words that are left; either may be missing. */
function endsIn(rest: string, kazakh: boolean): { from: string | null; to: string | null; more: string[]; far: boolean } {
  const got = (from: string | undefined, to: string | undefined, more: string[] = [], far = true) => ({ from: (from && (HERE.test(from.trim()) ? from.trim() : clean(from))) || null, to: (to && clean(to)) || null, more, far });
  const s = rest.replace(/\s+/g, ' ').replace(/(?:\s*,\s*)+/g, ', ').replace(/^[\s,]+|[\s,?!.]+$/g, '');
  let m = new RegExp(`${L}(?:из|от|с|со)\\s+${NAME},?\\s+(?:в|во|до|на|к)\\s+${NAME}(?=\\s*(?:[,;?!]|$|\\s(?:и|а|но|чтобы)\\s))`, 'iu').exec(s);
  if (m) return got(m[1], m[2]);
  m = new RegExp(`${L}(?:в|во|до|на|к)\\s+${NAME}\\s+(?:из|от)\\s+${NAME}(?=\\s*(?:[,;?!]|$|\\s(?:и|а|но|чтобы)\\s))`, 'iu').exec(s);
  if (m) return got(m[2], m[1]);
  m = new RegExp(`${L}from\\s+${NAME},?\\s+(?:to|into)\\s+${NAME}(?=\\s*(?:[,;?!]|$|\\s(?:and|but)\\s))`, 'iu').exec(s);
  if (m) return got(m[1], m[2]);
  m = new RegExp(`${L}(?:to|get\\s+to)\\s+${NAME}\\s+from\\s+${NAME}(?=\\s*(?:[,;?!]|$|\\s(?:and|but)\\s))`, 'iu').exec(s);
  if (m) return got(m[2], m[1]);
  m = /([\p{L}\p{N}][\p{L}\p{N}’' -]*?)(?:дан|ден|тан|тен|нан|нен),?\s+([\p{L}\p{N}][\p{L}\p{N}’' -]*?)(?:ға|ге|қа|ке|на|не)(?![\p{L}\p{N}])/iu.exec(s);
  if (m) return got(m[1], m[2]);
  const dash = s.split(/\s+[-–—→]\s+|\s*→\s*/);
  if (dash.length > 1) {
    const all = dash.map((x) => clean(x.replace(/,.*$/, ''))).filter(Boolean);
    if (all.length > 1) return got(all[0], all.at(-1), all.slice(1, -1));
  }
  m = new RegExp(`${L}(?:из|от|from)\\s+${NAME}(?=\\s*(?:[,;?!]|$))`, 'iu').exec(s);
  if (m) return got(m[1], undefined);
  m = new RegExp(`${L}(?:в|во|до|к|на|to)\\s+(?!\\d{1,2}(?:[:.]|\\s|$))${NAME}(?=\\s*(?:[,;?!]|$|\\s(?:и|а|но|чтобы|and)\\s))`, 'iu').exec(s);
  if (m) return got(undefined, m[2] ?? m[1]);
  m = /([\p{L}\p{N}][\p{L}\p{N}’' -]*?)(?:ға|ге|қа|ке)(?:\s+дейін)?(?![\p{L}\p{N}])/iu.exec(s);
  if (m && kazakh) return got(undefined, m[1]);
  m = /([\p{L}\p{N}][\p{L}\p{N}’' -]*?)(?:дан|ден|тан|тен|нан|нен)(?![\p{L}\p{N}])/iu.exec(s);
  if (m && kazakh) return got(m[1], undefined);
  return got(undefined, undefined, [], false);
}

/** Reads a request about the way; `null`: it is another one. `on`: a way stands on the map now, and short words are about it. */
export function readRoadText(said: string, on: boolean): RoadAsk | null {
  // "Leave Almaty to be in Talgar by nine" is a way from Almaty.
  const text = said.replace(/(?<!\p{L})leave\s+(?!from(?!\p{L}))(\p{Lu}.*?)\s+(?:to|and)\s+(?:be|get|arrive|reach)\s+(?:in|at|to)\s+/iu, (whole, town: string) => (/^\p{Lu}/u.test(town) ? `leave from ${town} to ` : whole));
  let rest = ` ${text.replace(/[\u00A0?!]/g, ' ').replace(/\s+/g, ' ')} `;
  const kazakh = /[әғқңөұүһі]/iu.test(text);
  const take = (r: string | RegExp, by = ' , '): RegExpExecArray | null => {
    const m = new RegExp(typeof r === 'string' ? `${L}(?:${r})${R}` : r.source, 'iu').exec(rest);
    if (m) rest = `${rest.slice(0, m.index)}${by}${rest.slice(m.index + m[0].length)}`;
    return m;
  };

  /* What a car burns and what it costs: kept, not asked again. */
  const MONEY = '(тенге|теңге|тг|₸|руб\\p{L}*|₽|р|сом\\p{L}*|сум\\p{L}*|доллар\\p{L}*|\\$|евро|€|euros?|dollars?|usd|eur|kzt|rub)?';
  const litres = new RegExp(`${L}(?:расход\\p{L}*|шығын\\p{L}*|consumption|uses|burns)\\s*(?:топлива|бензина|—|-|:|is|of)?\\s*(\\d+(?:[.,]\\d+)?)\\s*(?:л|литр\\p{L}*|l|lit(?:er|re)s?)?${R}|(\\d+(?:[.,]\\d+)?)\\s*(?:л|литр\\p{L}*|l|lit(?:er|re)s?)\\s*(?:на|per|/)\\s*(?:100|сто|a\\s+hundred)|100\\s*(?:км|шақырым)\\p{L}*\\s+(\\d+(?:[.,]\\d+)?)\\s*(?:л|литр\\p{L}*)`, 'iu').exec(rest);
  const price = new RegExp(`${L}(?:бензин\\p{L}*|топлив\\p{L}*|дизел\\p{L}*|солярк\\p{L}*|жанармай\\p{L}*|литр\\p{L}*|petrol|gas|fuel|diesel)\\s*(?:по|стоит|—|-|:|is|costs|at|құны|бағасы)?\\s*(\\d+(?:[.,]\\d+)?)\\s*${MONEY}(?![\\p{L}\\p{N}])`, 'iu').exec(rest);
  if (litres || price) {
    const value = (s: string | undefined) => (s === undefined ? null : Number(s.replace(',', '.')));
    const l = value(litres?.[1] ?? litres?.[2] ?? litres?.[3]);
    const p = value(price?.[1]);
    if ((l !== null && l > 0 && l < 200) || (p !== null && p > 0)) return { kind: 'fuel', litres: l, price: p, money: price?.[2] ?? null };
  }

  let profile: Profile | null = null;
  if (MEET.test(rest)) {
    for (const [p, r] of MODES) if (!profile && take(r)) profile = p;
    take(MEET);
    take('(?:чтобы|так\\s+чтобы)\\s+[^,]*?(?:близко|удобно|недалеко|одинаково|поровну|ближе|быстро)(?:\\s+(?:всем|было|ехать|добираться|доехать))*|(?:бәрімізге|бәріне|барлығына)\\s+[^,]*?(?:жақын|ыңғайлы)(?:\\s+бол\\p{L}*)?|(?:so\\s+)?(?:that\\s+)?(?:it\\s+is\\s+|it[’\']s\\s+)?(?:close|fair|convenient|equally\\s+far|near)\\s+(?:to|for)\\s+(?:all|everyone|everybody|us\\s+all|all\\s+of\\s+us)');
    const names = rest.split(/[,;]|\s(?:и|а|and|және|мен|бен|пен|between|между)(?=\s)/iu).map((s) => clean(s)).filter((s) => s.length > 1);
    return { kind: 'meet', names: names.filter((n, i) => names.indexOf(n) === i), profile };
  }

  if (ZONE.test(rest) && !/(?:^|\s)где\s.*(?:успе|уйти|уех)/iu.test(rest)) {
    const t = timesIn(rest);
    if (t && !any('дн(?:я|ей)|недел\\p{L}*|күн\\p{L}*|days?|weeks?').test(rest)) {
      rest = t.rest;
      for (const [p, r] of MODES) if (!profile && take(r)) profile = p;
      if (!profile && /дойд|дойти|добег|walk|жаяу/iu.test(rest)) profile = 'foot';
      if (!profile && /cycle/iu.test(rest)) profile = 'bicycle';
      const { from } = endsIn(rest.replace(ZONE, ' , ').replace(any('за|for|within|in|ішінде|в\\s+пределах'), ' , '), kazakh);
      return { kind: 'zone', from, minutes: [...new Set(t.minutes)].sort((a, b) => a - b).slice(0, 6), profile };
    }
  }

  const avoid = AVOIDS.flatMap(([a, r]) => (take(r) ? [a] : []));
  const weather = !!take(WEATHER);
  const cost = !!take(COST);
  const lead = !!take(LEAD);
  const asksWhen = !!take(LEAVE_WHEN);
  for (const [p, r] of MODES) if (!profile && take(r)) profile = p;
  if (profile === null && any('дойти|идти\\s+(?:из|от|до)|walk\\s+(?:from|to)').test(rest)) profile = 'foot';

  /* The hour to be there, or to set off. */
  let ahead: number | null = null;
  // "Быть в Астане завтра к 18": the day does not part the place from the hour.
  if (take('послезавтра|бүрсігүні|(?:the\\s+)?day\\s+after\\s+tomorrow', ' ')) ahead = 2;
  else if (take('завтра|ертең|tomorrow', ' ')) ahead = 1;
  else if (take('сегодня|бүгін|today|tonight', ' ')) ahead = 0;
  let by: When | null = null;
  let leave: When | null = null;
  const when = (at: number | null): When | null => (at === null ? null : { at, ahead });
  const BE = '(?:чтобы\\s+)?(?:(?:быть|приехать|успеть|прибыть|прийти|попасть|доехать|добраться|там)(?:\\s+(?:там|на\\s+месте))?(?:\\s+(?:в|во|до|на)\\s+(?!\\d)[^,\\d]*?)?\\s+)?';
  const word = NUMBERS.map(([w]) => w).join('|');
  let m = take(`${BE}(?:к|ко)\\s+(${word})${HALF}`);
  if (m) {
    const n = NUMBERS.find(([w]) => new RegExp(`^(?:${w})$`, 'iu').test(m![1]!))![1];
    by = when(hourOf(String(n), undefined, m[2]));
  }
  // The place that stood between the verb and the hour is kept: "быть в Талгаре к 9:00".
  const place = (s: string) => /(?:быть|приехать|успеть|прибыть|прийти|попасть|доехать|добраться)\s+((?:в|во|до|на)\s+[^,\d]+?)\s+(?:к|ко)\s/iu.exec(s)?.[1];
  const kept = m && place(m[0]);
  if (kept) rest = `${rest} , ${kept} `;
  if (!by && (m = take(`${BE}(?:к|ко)\\s+${HOUR}`))) {
    by = when(hourOf(m[1]!, m[2], m[3]));
    const p = place(m[0]);
    if (p) rest = `${rest} , ${p} `;
  }
  if (!by && (m = take(`(?:to\\s+)?(?:(?:be|get|arrive|make\\s+it)(?:\\s+(?:there|here))?(?:\\s+((?:in|to|at)\\s+(?!\\d)[^,\\d]+?))?\\s+)?by\\s+${HOUR}`))) {
    by = when(hourOf(m[2]!, m[3], m[4]));
    if (m[1]) rest = `${rest} , ${m[1].replace(/^(?:in|at)/i, 'to')} `;
  }
  if (!by && (asksWhen || lead) && (m = take(`(?:arrive|be\\s+there|get\\s+there)\\s+(?:at)\\s+${HOUR}`))) by = when(hourOf(m[1]!, m[2], m[3]));
  if (!by && (m = take(`(?:(таңғы|кешкі|түскі|таңертең)\\s+)?(?:сағат\\s+)?(\\d{1,2})(?:[:.](\\d{2}))?\\s*-?\\s*(?:ға|ге|қа|ке)(?:\\s+(?:дейін|жету|бару|үлгеру|болу)\\p{L}*)*`))) by = when(hourOf(m[2]!, m[3], undefined, m[1]));
  if (!by && asksWhen && (m = take(`(?:(таңғы|кешкі|түскі|таңертең)\\s+)?(?:сағат\\s+)?(\\d{1,2})(?:[:.](\\d{2}))?\\s*-?\\s*(?:да|де|та|те)`))) by = when(hourOf(m[2]!, m[3], undefined, m[1]));
  if (!by && (m = take(`(?:выезд\\p{L}*|выех\\p{L}*|выезжа\\p{L}*|выйд\\p{L}*|отправ\\p{L}*|leaving|leave|departing|start(?:ing)?)\\s*(?:в|at)?\\s*${HOUR}`) ?? take(`(?:в|at)\\s+(\\d{1,2})[:.](\\d{2})${HALF}`))) leave = when(hourOf(m[1]!, m[2], m[3]));

  /* Where to stop on the way. */
  const via: string[] = [];
  const END = '(?=\\s*(?:[,;?!]|$|\\s(?:и|а|потом|затем|and|then)\\s|\\s(?:из|от|до|from|to)\\s))';
  const STOP = `(?:(?:с\\s+)?(?:остановк\\p{L}*|остановись|остановиться|остановимся|заезд\\p{L}*|заедем|за[её]дь|заедьте|заехать|заезжай|заезжая|заскочи\\p{L}*|заверни\\p{L}*)(?:\\s+по\\s+(?:пути|дороге))?\\s+(?:в|во|на|к)|через|stop(?:ping)?(?:\\s+(?:off|over|by))?\\s+(?:in|at)|with\\s+a\\s+stop\\s+(?:in|at)|via|passing\\s+through|by\\s+way\\s+of)\\s+${NAME}${END}`;
  for (let i = 0; i < 8; i++) {
    // "Through two hours" is a time.
    const s = new RegExp(`${L}${STOP}`, 'iu').exec(rest);
    if (!s || /^(?:\d+\s*)?(?:мин|час|полчаса|недел|дн|день|месяц|год|пару|minutes|hours)/iu.test(s[1]!)) break;
    rest = `${rest.slice(0, s.index)} , ${rest.slice(s.index + s[0].length)}`;
    for (const x of s[1]!.split(/\s(?:и|and)\s/iu)) if (clean(x)) via.push(clean(x));
    // "Через Талгар и Есик", "через Талгар, Есик"
    for (let next = /^\s*,\s*(?:и|and|потом|затем|then)\s+(?!(?:в|из|до|от|без|на|к|to|from|without)\s)([\p{Lu}][^,;?!]*?)(?=\s*(?:[,;?!]|$))/u.exec(rest.slice(s.index)); next; next = null) {
      via.push(clean(next[1]!));
      rest = `${rest.slice(0, s.index)} , ${rest.slice(s.index + next[0].length)}`;
    }
  }
  for (let i = 0; i < 4; i++) {
    m = /([\p{L}\p{N}][\p{L}\p{N}’'-]*)\s+арқылы(?!\p{L})/u.exec(rest) ?? /([\p{L}\p{N}][\p{L}\p{N}’'-]*?)(?:ға|ге|қа|ке|на|не)\s+(?:соғ|соқ|кір|аялда|тоқта)\p{L}*(?:\s+(?:өт|кет|шық|шығ|бар)\p{L}*)?/iu.exec(rest);
    if (!m) break;
    rest = `${rest.slice(0, m.index)} , ${rest.slice(m.index + m[0].length)}`;
    if (clean(m[1]!)) via.push(clean(m[1]!));
  }
  if (via.some((v) => THING.test(v))) return null;

  const { from, to, more, far } = endsIn(rest, kazakh);
  const all = [...via, ...more];
  const special = avoid.length > 0 || weather || cost || lead || via.length > 0 || by !== null || (profile !== null && profile !== 'car');
  if (!special && !(on && profile === 'car')) return null;
  const ask: RouteAsk = { kind: 'route', from, to, via: all, profile, avoid, by, leave, weather, cost, lead };
  const left = clean(rest.replace(/,/g, ' '));
  // Both ends, or one of them and a word of a journey, or nothing but what is asked of the way that is shown.
  if (from && to) return special ? ask : null;
  if (far && (from || to) && (TRIP.test(text) || lead || by || avoid.length || cost || weather)) return ask;
  if (on && !from && !to) return left.length < 3 || /^(?:а\s|и\s)?\p{L}{1,12}$/u.test(left) ? ask : null;
  return !from && !to && left.length < 3 && (weather || lead || (asksWhen && by) || avoid.length > 0 || via.length > 0 || cost) ? ask : null;
}
