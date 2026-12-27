import type { Profile } from '../../lib/api';

/** Of the day, minutes. */
export type Clock = number;
export interface DayAsk {
  /** Where the places are: named in the words, rows of the table, saved ones, or `these`: whatever was shown last. */
  from: 'names' | 'table' | 'saved' | 'these';
  names: string[];
  /** "Абая 10, Сатпаева 22 в Алматы": the town of all of them. */
  town: string | null;
  /** What is left of the words about the table: "филиалы в Алматы". Empty: all of its rows. */
  filter: string;
  start: string | null;
  back: boolean;
  /** Minutes at each place; `null`: nobody has said it. */
  stay: number | null;
  leave: Clock | null;
  until: Clock | null;
  /** Days from now, or a day of the week from Sunday; `null`: the next time that this hour comes. */
  day: { ahead: number } | { week: number } | null;
  profile: Profile;
}

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}])';
const any = (s: string) => new RegExp(`${L}(?:${s})${R}`, 'iu');

const CALLS = any(
  [
    'объед(?:ь|ьте|у|ем|ешь|ут|и|ите)|объехать|объезжа[йюе]\\p{L}*|объезди\\p{L}*|объезд(?:а|ом|у|ы)?|обойти|обойд\\p{L}*|развез\\p{L}*|развоз\\p{L}*',
    '(?:в каком|какой|лучший|оптимальный|в лучшем|в оптимальном)\\s+поряд\\p{L}+',
    '(?:посети\\p{L}*|заех\\p{L}*|побыва\\p{L}*|успе\\p{L}*)(?=.*за\\s+(?:один\\s+|рабочий\\s+)?день)',
    'аралап\\s+(?:шы[ғқк]|өт|кел|бол)\\p{L}*|(?:қай|қандай|ең жақсы|тиімді)\\s+рет\\p{L}*|айналып\\s+(?:шы[ғқк]|өт)\\p{L}*|аралау\\s+(?:жоспар|рет|тәртіб)\\p{L}*',
    '(?:best|optimal|shortest|right|what|which)\\s+order|(?:visit|see|do|cover|drive\\s+(?:to|around|through|round)|go\\s+(?:to|round|around|through)|get\\s+(?:to|around|round))(?=.*(?:in\\s+(?:a|one)\\s+(?:single\\s+)?day))|(?:plan|make)\\s+(?:a|my|the)\\s+(?:round|rounds|delivery|day trip)|round\\s+trip\\s+(?:of|through|to|via|around)',
  ].join('|'),
);
/** A way round something that is in the way is not a round of visits. */
const DETOUR = /объ(?:езд|ехать|едь)\S*\s+(?:вокруг|пробк|ремонт|перекрыт|авари|затор)|маршрут\S*\s+в\s+объезд/iu;

const THINGS = any(
  'точ(?:ки|ек|кам|ку|ках)|адрес(?:а|ов|ам|ах)?|филиал\\p{L}*|магазин\\p{L}*|объект\\p{L}*|строк\\p{L}*|клиент\\p{L}*|офис\\p{L}*|склад\\p{L}*|заказ\\p{L}*|аптек\\p{L}*|отделени\\p{L}*|таблиц\\p{L}*|остановк\\p{L}*|школ\\p{L}*|ресторан\\p{L}*|кафе|банкомат\\p{L}*|' +
    'нүкте\\p{L}*|мекенжай\\p{L}*|дүкен\\p{L}*|нысан\\p{L}*|кеңсе\\p{L}*|қойма\\p{L}*|бөлімше\\p{L}*|тапсырыс\\p{L}*|дәріхана\\p{L}*|кесте\\p{L}*|' +
    'points?|stops?|branch(?:es)?|stores?|shops?|address(?:es)?|customers?|clients?|offices?|warehouses?|orders|pharmac(?:y|ies)|rows|table|deliveries|sites',
);
const THESE = any('эти(?:х|м)?\\s+(?:\\d+\\s+)?(?:мест\\p{L}*|город\\p{L}*)|осы\\s+(?:\\d+\\s+)?(?:жер|қала|орын)\\p{L}*|(?:these|those)\\s+(?:\\d+\\s+)?(?:places|cities|towns)|их\\s+все|их');
const SAVED = any('(?:мои|моим|моих|сохран[её]нн\\p{L}*|избранн\\p{L}*)\\s+(?:сохран[её]нн\\p{L}*\\s+)?(?:мест\\p{L}*|точ\\p{L}*|метк\\p{L}*)|(?:менің\\s+|сақталған\\s+)(?:сақталған\\s+)?(?:жер|орын|нүкте)\\p{L}*|(?:my|saved)\\s+(?:saved\\s+)?(?:places|points|pins)');

const HOUR = '(\\d{1,2})(?:[:.](\\d{2}))?';
const clock = (h: string | undefined, m: string | undefined, half = ''): Clock | null => {
  let hour = Number(h);
  if (/^(?:pm|p\.m|вечера|дня|кешкі|түскі)/i.test(half) && hour < 12) hour += 12;
  if (/^am/i.test(half) && hour === 12) hour = 0;
  return h !== undefined && hour <= 24 && Number(m ?? 0) < 60 ? hour * 60 + Number(m ?? 0) : null;
};
const WEEK = [
  /воскресень|жексенбі|sunday/i, /понедельник|дүйсенбі|monday/i, /вторник|сейсенбі|tuesday/i, /сред[уы]|сәрсенбі|wednesday/i, /четверг|бейсенбі|thursday/i, /пятниц|жұма|friday/i, /суббот|сенбі|saturday/i,
];
const EACH = '(?:на|в|у)\\s+(?:кажд\\p{L}*\\s*)?(?:точк\\p{L}*|мест\\p{L}*|остановк\\p{L}*|адрес\\p{L}*|клиент\\p{L}*|магазин\\p{L}*|филиал\\p{L}*|объект\\p{L}*|кажд\\p{L}*|город\\p{L}*|визит\\p{L}*)';
const EACH_EN = '(?:each|apiece|(?:per|a|at each|at every|in each|for each)\\s+(?:stop|place|point|visit|branch|store|shop|address|customer|client|city|town|one)|at each)';

/** What the words are before and between the names. */
const FILLER = new RegExp(
  `^(?:${[
    'как|лучше|всего|мне|нам|я|мы|надо|нужно|хочу|хотим|можно|можешь|помоги|пожалуйста|и|а|в|во|на|по|за|с|со|к|до|из|то|чтобы|если|сделай|построй|составь|спланируй|рассчитай|посчитай|покажи|найди|дай|план|планом|маршрут|путь|быстро|быстрее|быстрее всего|оптимально|порядок|порядке|посетить|объехать|заехать|побывать|успеть|города|городов|город|места|мест|все|всех|всё|эти|этих|один|одну|день|дня|рабочий|машине|авто|автомобиле|каком|какой|потом|затем|также|ещё|еще|точек|точки|моих|мои',
    'қалай|дұрыс|жақсы|тиімді|маған|бізге|керек|өтінемін|жоспар|жоспарла|жоспарын|жаса|құр|маршрут|барлық|барлығын|осы|бұл|қалаларды|қалаларын|қалаларын|қала|жерлерді|бір|күнде|күн|көлікпен|және|мен|бен|пен|болады|қай|ретпен',
    'how|what|which|the|best|order|to|a|an|my|our|i|we|us|me|please|plan|make|build|route|trip|through|via|of|all|these|those|this|places|cities|towns|visit|see|go|drive|is|do|should|can|could|want|need|in|one|single|day|and|by|car|then|for|with|around|fastest|quickest|way|it|them',
  ].join('|')})$`,
  'iu',
);
const clean = (s: string) => {
  const words = s.replace(/["«»“”?!:()]/g, ' ').split(/\s+/).filter(Boolean);
  while (words.length && FILLER.test(words[0]!)) words.shift();
  while (words.length && FILLER.test(words.at(-1)!)) words.pop();
  return words.join(' ').replace(/[.,;]+$/, '').trim();
};
const PARTS = /[,;→\n]|\s[-–—]\s|\s(?:и|потом|затем|а также|плюс|и затем|and|then|plus|және|мен|бен|пен|содан кейін)(?=\s)/iu;

/** Reads a request to visit many places; `null`: it is another one. */
export function readDayText(text: string, table: boolean): DayAsk | null {
  if (!CALLS.test(text) || DETOUR.test(text)) return null;
  let rest = ` ${text.replace(/\u00A0/g, ' ').replace(/\s+/g, ' ')} `;
  /** Finds a phrase and takes it out. */
  const take = (r: string): RegExpExecArray | null => {
    const m = new RegExp(r, 'iu').exec(rest);
    if (m) rest = `${rest.slice(0, m.index)} , ${rest.slice(m.index + m[0].length)}`;
    return m;
  };

  /* How long at each place. */
  let stay: number | null = null;
  const minutes = (n: string, unit: string) => Math.round(Number(n.replace(',', '.')) * (/^(?:ч|h|с)/i.test(unit) ? 60 : 1));
  const HALF = 'полчаса|пол\\s?часа|half\\s+an\\s+hour|жарты\\s+сағат\\p{L}*';
  const ONE = 'часу|час|an\\s+hour|one\\s+hour|бір\\s+сағат\\p{L}*';
  const LONG = 'полтора\\s+часа|полутора\\s+час\\p{L}*';
  const AMOUNT = `(\\d+(?:[.,]\\d+)?)\\s*-?(мин\\p{L}*|час\\p{L}*|ч|minutes?|mins?|hours?|h|сағат\\p{L}*)`;
  const said = take(`${L}(?:по\\s+)?${AMOUNT}\\.?\\s+(?:${EACH}|${EACH_EN})${R}`) ?? take(`${L}(?:по|стоянк\\p{L}*(?:\\s+по)?|әр(?:бір)?\\s+\\p{L}+)\\s+${AMOUNT}${R}`) ?? take(`${L}(\\d+)\\s*(минуттан|сағаттан)${R}(?:\\s+тұр\\p{L}*)?`);
  if (said) stay = minutes(said[1]!, said[2]!);
  else
    for (const [w, n] of [[HALF, 30], [LONG, 90], [ONE, 60]] as const)
      if (stay === null && (take(`${L}(?:по\\s+)(?:${w})${R}(?:\\s+${EACH}${R})?`) ?? take(`${L}(?:по\\s+)?(?:${w})\\s+(?:${EACH}|${EACH_EN})${R}`) ?? take(`${L}әр(?:бір)?\\s+\\p{L}+\\s+(?:${w})${R}`))) stay = n;
  if (stay === null && take(`${L}(?:без\\s+(?:остановок|стоянок)|не\\s+останавлива\\p{L}*|without\\s+stopping|тоқтамай)${R}`)) stay = 0;

  /* The hours. */
  let leave: Clock | null = null;
  let until: Clock | null = null;
  const HALVES = '(?:\\s*(?:часов|часа|час|ч|утра|вечера|дня|am|pm|a\\.m\\.?|p\\.m\\.?))';
  const span = take(`${L}(?:с|from|between)\\s+${HOUR}(${HALVES}?)\\s*(?:до|to|till|until|and|-|–|—)\\s*${HOUR}(${HALVES}?)${R}`) ?? take(`${L}(?:сағат\\s+)?${HOUR}()\\s*-?\\s*(?:дан|ден|тан|тен|нан|нен)\\s+${HOUR}()\\s*-?\\s*(?:ға|ге|қа|ке)\\s+дейін`);
  if (span) [leave, until] = [clock(span[1], span[2], span[3]!.trim()), clock(span[4], span[5], span[6]!.trim())];
  const later = !span && (take(`${L}(?:(?:закончить|вернуться|верн\\p{L}+|быть|успеть|назад|обратно|домой)\\s+)?(?:до|к)\\s+${HOUR}(${HALVES}|(?=\\s*[,.;]|\\s*$)|(?<=:\\d{2}))${R}`) ?? take(`${L}(?:(?:be\\s+)?back\\s+|finish\\s+|return\\s+)?(?:by|until|till|before)\\s+${HOUR}(${HALVES}?)${R}(?!\\s*(?:min|stop|place|km))`) ?? take(`${L}(?:сағат\\s+)?${HOUR}()\\s*-?\\s*(?:ға|ге|қа|ке)\\s+дейін`));
  if (later) until = clock(later[1], later[2], later[3]!.trim());
  const home = !!later && /вернуть|верн[её]|назад|обратно|домой|back|return/i.test(later[0]);
  const GO = 'выезд\\p{L}*|выех\\p{L}*|выезж\\p{L}*|старт\\p{L}*|нач(?:ать|ало|н[уиё]|ин)\\p{L}*|отправ\\p{L}*|поех\\p{L}*|leav\\p{L}*|start\\p{L}*|depart\\p{L}*|begin\\p{L}*|set(?:ting)?\\s+off';
  const early = !span && (take(`${L}(?:${GO})\\s*(?:в|с|at|—|-|:)?\\s*${HOUR}(${HALVES}?)${R}`) ?? take(`${L}(?:в|at)\\s+${HOUR}(${HALVES}?)\\s+(?:${GO})${R}`) ?? take(`${L}(?:(?:сағат|таңғы|таңертеңгі)\\s+)*${HOUR}()\\s*-?\\s*(?:да|де|та|те|дан|ден)\\s+(?:шы[ғқ]|баста|жолға)\\p{L}*`) ?? take(`${L}(?:в|at)\\s+${HOUR}(${HALVES}|(?<=:\\d{2}))${R}`));
  if (early) leave = clock(early[1], early[2], early[3]!.trim());

  /* The day and what one goes on. */
  let day: DayAsk['day'] = null;
  if (take(`${L}(?:послезавтра|бүрсігүні|(?:the\\s+)?day\\s+after\\s+tomorrow)${R}`)) day = { ahead: 2 };
  else if (take(`${L}(?:завтра(?:\\s+утром)?|ертең|tomorrow(?:\\s+morning)?)${R}`)) day = { ahead: 1 };
  else if (take(`${L}(?:сегодня|бүгін|today)${R}`)) day = { ahead: 0 };
  else {
    const w = take(`${L}(?:(?:в|во|on|next)\\s+)?(?:воскресенье|понедельник|вторник|среду|четверг|пятницу|субботу|(?:жексенбі|дүйсенбі|сейсенбі|сәрсенбі|бейсенбі|жұма|сенбі)(?:де|да)?(?:\\s+күні)?|sunday|monday|tuesday|wednesday|thursday|friday|saturday)${R}`);
    if (w) day = { week: WEEK.findIndex((r) => r.test(w[0])) };
  }
  const profile: Profile = take(`${L}(?:на\\s+велосипед\\p{L}*|велосипедпен|by\\s+(?:bike|bicycle)|cycling)${R}`) ? 'bicycle' : take(`${L}(?:пешком|жаяу|on\\s+foot|walking)${R}`) ? 'foot' : take(`${L}(?:на\\s+(?:грузовик\\p{L}*|фур\\p{L}*)|жүк\\s+көлігі\\p{L}*|by\\s+truck)${R}`) ? 'truck' : 'car';
  if (/обойти|обойд/iu.test(text) && profile === 'car' && !/машин|авто/iu.test(text)) return null;
  take(`${L}(?:на\\s+(?:машине|авто(?:мобиле)?)|көлікпен|машинамен|by\\s+car)${R}`);
  take(`${L}(?:за\\s+(?:один\\s+|рабочий\\s+|целый\\s+)*день|бір\\s+күн(?:де|ішінде|\\s+ішінде)|(?:in|within)\\s+(?:a|one)\\s+(?:single\\s+|working\\s+)?day)${R}`);

  /* Where from, and whether back there. */
  let back = home;
  let start: string | null = null;
  const NAME = '([\\p{L}\\p{N}][^,;]*?)(?=\\s*(?:[,;]|\\s(?:и|and|және|then|потом)\\s|$))';
  if (take(`${L}(?:(?:но\\s+|и\\s+)?не\\s+(?:надо\\s+|нужно\\s+)?возвраща\\p{L}*(?:\\s+(?:в начало|обратно|назад))?|возвраща\\p{L}*\\s+не\\s+(?:надо|нужно)|без\\s+возврат\\p{L}*|в\\s+одну\\s+сторону|қайтпа\\p{L}*|қайтудың\\s+қажеті\\s+жоқ|оралмай\\p{L}*|(?:without|no|not|don['’]t|do\\s+not)\\s+(?:return\\p{L}*|com\\p{L}+\\s+back|going\\s+back)(?:\\s+to\\s+(?:the\\s+)?start)?|one[- ]way)${R}`)) back = false;
  else if (take(`${L}(?:и\\s+)?(?:верн\\p{L}+|возврат\\p{L}*|с\\s+возврат\\p{L}*)\\s*(?:в\\s+начал\\p{L}+|обратно|назад|домой|к\\s+началу|туда\\s+же|в\\s+исходную\\s+точку)?(?=\\s*(?:[,;.!?]|$|\\s(?:и|а|но)\\s))`) ?? take(`${L}(?:(?:бастапқы|сол|басталған)\\s+(?:жерге|нүктеге)\\s+|кері\\s+|үйге\\s+)?(?:қайтып\\s+(?:кел|орал)|қайт|орал)\\p{L}*${R}`) ?? take(`${L}(?:and\\s+)?(?:return\\p{L}*|(?:come|coming|get|go)\\s+back|back)(?:\\s+(?:to\\s+(?:the\\s+)?(?:start|beginning)|home))?(?=\\s*(?:[,;.!?]|$|\\sand\\s))|${L}round\\s+trip${R}`)) back = true;
  else {
    const to = take(`${L}(?:и\\s+)?(?:верн\\p{L}+\\s+(?:обратно\\s+)?в|(?:and\\s+)?(?:return|come\\s+back|go\\s+back|back)\\s+to)\\s+${NAME}`);
    if (to) [back, start] = [true, clean(to[1]!)];
  }
  const from =
    take(`${L}(?:${GO})\\s+(?:из|от|с|со|в|from|in|at)\\s+${NAME}`) ??
    take(`${L}([\\p{L}-]+(?:\\s[\\p{L}-]+)?)(?:дан|ден|тан|тен|нан|нен)\\s+(?:баста|шы[ғқ])\\p{L}*`) ??
    (/(?:^|\s)(?:из|от|from)\s+(?!таблиц|файл|списк|the\s+table|my|мо|эт|них)/iu.test(rest) ? take(`${L}(?:из|от|from)\\s+${NAME}`) : null);
  if (from) start = clean(from[1]!) || start;
  // "Выезд из Алматы в 9": the hour is no part of the name.
  const hour = start && new RegExp(`^(.*\\S)\\s+(?:в|at)\\s+${HOUR}(${HALVES}?)$`, 'iu').exec(start);
  if (hour) [start, leave] = [hour[1]!, leave ?? clock(hour[2], hour[3], hour[4]!.trim())];
  take(`${L}(?:${GO})${R}`);
  rest = rest.replace(new RegExp(CALLS.source, 'giu'), ' ');

  const ask = { town: null, filter: '', names: [], start, back, stay, leave, until, day, profile } satisfies Partial<DayAsk>;
  if (SAVED.test(rest)) return { ...ask, from: 'saved' };
  const list = rest.split(PARTS).map(clean).filter((s) => s.length > 1 && !/^\d+$/.test(s));
  if (THINGS.test(rest)) {
    const filter = clean(rest.replace(/\s*,\s*/g, ' ').replace(any('эти(?:х|м|ми)?|все(?:х|м)?|мои(?:х|м)?|наш\\p{L}*|осы|барлық|these|those|all|my|our|каждую|каждый'), ' '));
    // "Эти 8 точек": how many there are is known.
    const only = clean(filter.replace(/\d+/g, ' ').replace(new RegExp(THINGS.source, 'giu'), ' ').replace(any('из|в|the|in|from'), ' '));
    return { ...ask, from: 'table', filter: only ? filter : '' };
  }
  if (THESE.test(rest) && list.every((x) => THESE.test(x) || x.length < 4)) return { ...ask, from: table ? 'table' : 'these' };
  let town: string | null = null;
  // "…, Достык 97 в Алматы"
  const end = /^(.*\d\S*)\s+(?:в|in)\s+(\p{L}.*)$/iu.exec(list.at(-1) ?? '');
  if (end) {
    list[list.length - 1] = end[1]!;
    town = end[2]!;
  }
  const names = list.filter((n, i) => list.indexOf(n) === i);
  // To go round one place, "объехать Байкал", is something else.
  if (names.length + (start && !names.includes(start) ? 1 : 0) < 2 || (names.length < 2 && !back)) return null;
  return { ...ask, from: 'names', names, town };
}
