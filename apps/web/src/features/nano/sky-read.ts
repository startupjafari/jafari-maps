import { nameIn } from './questions';

/* Requests about the sky and the weather that need more than "the weather in …". Words only. */

export type SkyAsk =
  | { is: 'until'; where: string | null }
  | { is: 'best'; where: string | null; for: 'trip' | 'work' }
  | { is: 'calm'; where: string | null; tool: 'crane' | 'drone' | null; limit: number | null; day: number | null }
  | { is: 'sun'; where: string | null; what: 'set' | 'rise' | 'both'; day: number }
  | { is: 'shadow'; where: string | null; height: number | null; hour: number | null; day: number }
  | { is: 'ice'; where: string | null; to: string | null }
  | { is: 'air'; where: string | null }
  | { is: 'pass'; where: string | null };

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}\\p{N}_])';
export const any = (s: string, flags = 'iu') => new RegExp(`${L}(?:${s})${R}`, flags);

const RAIN = any('дожд\\p{L}*|ливен\\p{L}*|ливн\\p{L}*|снегопад\\p{L}*|снег\\p{L}*|осадк\\p{L}*|жаңбыр\\p{L}*|жауын\\p{L}*|нөсер\\p{L}*|қар|rain\\p{L}*|snow\\p{L}*|shower\\p{L}*');
const ENDS = any('конч\\p{L}*|законч\\p{L}*|прекрат\\p{L}*|перестан\\p{L}*|стихн\\p{L}*|пройд[её]т|бітеді|тоқтайды|тоқтар|басылады|аяқталады|(?:stops?|ends?|be over|let up|clear up|pass)');
const HOW_LONG = any('(?:сколько|долго|как долго)(?:\\s+ещ[её])?(?:\\s+будет)?\\s+(?:идти|лить)|ещ[её] долго|how long will (?:it|the \\p{L}+)|қашанға дейін|қанша уақыт');
const WHEN = any('когда|во сколько|в котором часу|через сколько|время|қашан|нешеде|сағат нешеде|when|what time');
const BEST = any('лучш\\p{L}*|подходящ\\p{L}*|удачн\\p{L}*|хорош\\p{L}*|в какой|какой|қай|ең жақсы|қолайлы|best|better|good|which');
const DAY = any('день|дни|дня|дн[ея]|когда|күн|күні|қашан|days?|when');
const TRIP = any('поездк\\p{L}*|поехать|ехать|съездить|выезд\\p{L}*|выехать|поход\\p{L}*|пикник\\p{L}*|шашлык\\p{L}*|рыбалк\\p{L}*|на природу|сапар\\p{L}*|жолға шығ\\p{L}*|серуен\\p{L}*|trip|travel|drive|picnic|hike|hiking|outing');
const WORK = any('стро(?:йк\\p{L}*|ительств\\p{L}*|ить)|бетон\\p{L}*|заливк\\p{L}*|фундамент\\p{L}*|кровл\\p{L}*|крыш\\p{L}*|фасад\\p{L}*|наружн\\p{L}* работ\\p{L}*|құрылыс\\p{L}*|іргетас\\p{L}*|construction|building work|concrete|pour\\p{L}*|roof\\p{L}*');
const CALM = any('без\\s+(?:сильного\\s+)?ветра|безветри\\p{L}*|окно\\s+по\\s+ветр\\p{L}*|слаб\\p{L}* вет\\p{L}*|тихо|жел\\s*сіз|желсіз|no wind|without wind|calm|low wind|wind window');
const CRANE = any('кран\\p{L}*|подъ[её]м\\p{L}* груз\\p{L}*|монтаж\\p{L}*|крандар\\p{L}*|cranes?|lifting');
const DRONE = any('дрон\\p{L}*|квадрокоптер\\p{L}*|коптер\\p{L}*|бпла|беспилотник\\p{L}*|drones?|quadcopter|uav');
const MAY = any('можно|когда|окно|ветер|ветр\\p{L}*|работать|запус\\p{L}*|летать|поднимать|қашан|болады|бола ма|жел\\p{L}*|when|can|window|fly|wind\\p{L}*|operate');
const SET = any('закат\\p{L}*|заход\\p{L}* солнц\\p{L}*|(?:сядет|садится|зайд[её]т) солнце|солнце (?:сядет|садится|зайд[её]т)|күн(?:нің)?(?: қашан| нешеде| сағат нешеде)? бат\\p{L}*|sunsets?|sun ?(?:goes|go|set)s? ?(?:down)?|стемнеет|темнеет|қараңғы түс\\p{L}*');
const RISE = any('рассвет\\p{L}*|восход\\p{L}*|(?:взойд[её]т|вста[её]т) солнце|солнце (?:взойд[её]т|вста[её]т)|күн(?:нің)?(?: қашан| нешеде| сағат нешеде)? шыға\\p{L}*|күннің шығуы|таң ат\\p{L}*|sunrises?|sun (?:rises?|comes? up)|dawn');
const LENGTH = any('длина дня|долгота дня|продолжительность дня|күн(?:нің)? ұзақтығы|day length|length of (?:the )?day');
const SHADOW = any('тен(?:ь|и|ью|ей)|затен\\p{L}*|көлеңке\\p{L}*|shadows?|shade');
const HOUSE = any('здани\\p{L}*|дом(?:а|ов|ом|у)?|постройк\\p{L}*|башн\\p{L}*|этаж\\p{L}*|высотк\\p{L}*|ғимарат\\p{L}*|үй\\p{L}*|қабат\\p{L}*|building|buildings|house|houses|tower|floors?|store?ys?');
const ICE = any('гололед\\p{L}*|гололёд\\p{L}*|голол[её]диц\\p{L}*|скользк\\p{L}*|наледь|обледене\\p{L}*|көктайғақ\\p{L}*|тайғақ\\p{L}*|жолда мұз|мұздақ\\p{L}*|black ice|icy|slippery|ice on the road\\p{L}*');
const AIR = any('воздух\\p{L}*|смог\\p{L}*|дымно|ауа|ауасы\\p{L}*|түтін\\p{L}*|тұман тұр|air|smog|pm\\s?2[.,]5');
const ADVICE = any('маск\\p{L}*|гулять|погулять|выходить|бегать|пробежк\\p{L}*|проветри\\p{L}*|спортом|тренир\\p{L}*|дыши\\p{L}* ли|посовет\\p{L}*|совет\\p{L}*|что делать|детям|реб[её]нк\\p{L}*|астмати\\p{L}*|вредно|серуенде\\p{L}*|далаға шығ\\p{L}*|жүгіру\\p{L}*|кеңес\\p{L}*|бетперде\\p{L}*|зиян\\p{L}*|mask|run|jog\\p{L}*|go out(?:side)?|exercise|advice|advise|ventilate|harmful');
const ISS = any('мкс|ғарыш станци\\p{L}*|хғс|космическ\\p{L}* станци\\p{L}*|iss|space station');
const PASS = any('пролет\\p{L}*|пролёт\\p{L}*|увиде\\p{L}*|увижу|над (?:нами|мной|головой)|ұшып өт\\p{L}*|fl(?:y|ies|ying) over|pass(?:es)?|see|visible|overhead');

/** Whatever may be asked, these are not parts of a name. */
const DROP = new RegExp(
  [
    'идти$|лить$|дожд|ливе?н|снег|осадк|конч|законч|прекра|перестан|стихн|пройд|жауын|жаңбыр|нөсер|бітеді|тоқта|басыл|аяқтал|rain|snow|shower|stops?$|ends?$|over$|until',
    'лучш|подходящ|удачн|хорош|какой|какая|какие|день|дни$|дня$|недел|күн|апта|қолайлы|жақсы|best|better|good|which|week|days?$|поезд|поех|съезд|выезд|выехать|поход|пикник|шашлык|рыбалк|природ|сапар|жолға|шығ|серуен|trip|travel|drive|picnic|hike|hiking|outing',
    'стро|бетон|заливк|фундамент|кровл|крыш|фасад|наружн|работ|құрылыс|іргетас|construction|building|concrete|pour|roof|work',
    'без$|ветр|ветер|безветр|окно|слаб|тихо|жел|wind|without|calm|window|кран|подъем|груз|монтаж|cranes?|lifting|дрон|квадрокоптер|коптер|бпла|беспилот|drones?|uav|запус|летать|полет|поднима|fly|flying|operate|порог|лимит|limit|threshold|скорост',
    'закат|заход|солнц|сядет|садится|зайдет|бат|sunset|sunrise|sun$|down$|темнеет|стемнеет|рассвет|восход|взойдет|встает|таң|ату|dawn|длина|долгота|продолжит|ұзақ|length|тень|тени|тенью|теней|затен|көлеңке|shadow|shade|здани|дом$|дома$|домов|дому$|постройк|башн|этаж|высотк|ғимарат|үй|қабат|house|tower|floor|stor|пада|түс|falls?$|cast|метр|metres?|meters?',
    'гололед|скользк|наледь|обледен|тайғақ|көктайғақ|мұз|icy$|ice$|slipper|дорог|трасс|трассе|жол|roads?$|highway|риск|опасн|қауіп|risk',
    'воздух|смог|дымно|ауа|түтін|air$|smog|маск|гулять|погулять|выходить|бегать|пробежк|проветри|спорт|тренир|дыш|совет|посовет|детям|ребенк|астмат|вредно|улиц|кеңес|жүгіру|бетперде|зиян|mask|run|jog|outside|exercise|advi|ventilate|harmful|wear',
    'мкс|хғс|iss$|станци|космическ|ғарыш|space|station|пролет|увид|увиж|видн|нами$|мной$|голов|ұшып|өтеді|өту|көр|flies|pass|see$|visible|overhead',
    'можно|можно|ли$|сколько|долго|будет|еще|ещё|через|время|часу|қашан|нешеде|сағат|болады|бола|ма$|ме$|ба$|бе$|when|what|time|can$|will|it$|the$|we$|i$|is$|there|моего|моем|үшін|for$|сегодня|завтра|послезавтра|бүгін|ертең|today|tomorrow|tonight|м\\/с|мс$|ms$|дейін',
  ].map((p) => `^(?:${p})`).join('|'),
);
const NUMBER = /(\d+(?:[.,]\d+)?)/;
const value = (m: RegExpExecArray | null) => (m ? Number(m[1]!.replace(',', '.')) : null);
const dayIn = (s: string) => (any('послезавтра|бүрсігүні|day after tomorrow').test(s) ? 2 : any('завтра\\p{L}*|ертең\\p{L}*|tomorrow').test(s) ? 1 : any('сегодня\\p{L}*|бүгін\\p{L}*|today|tonight').test(s) ? 0 : null);

/** "of Almaty and Taldykorgan": the two ends of a road. */
const ROAD = /(?:из|от|from)\s+(.+?)\s+(?:в|во|до|на|to)\s+(.+)$|(\p{Lu}[\p{L}-]+)\s*[–—-]\s+(\p{Lu}[\p{L}-]+)|(\p{Lu}[\p{L}-]+)[–—](\p{Lu}[\p{L}-]+)/u;

export function readSkyText(text: string): SkyAsk | null {
  const s = text.replace(/[«»"“”?!]/g, ' ').replace(/\s+/g, ' ').trim();
  const where = (t = s) => nameIn(t.replace(/\d+(?:[.,]\d+)?\s*(?:м\/с|м\b|m\/s|метр\p{L}*|этаж\p{L}*|қабат\p{L}*|floors?|metres?|meters?|:\d\d)?/giu, ' '), DROP);
  if (ISS.test(s) && (WHEN.test(s) || (PASS.test(s) && !/(?<!\p{L})(?:где|қайда|where)(?!\p{L})/iu.test(s)))) return { is: 'pass', where: where() };
  if (ICE.test(s)) {
    const m = ROAD.exec(s);
    const [a, b] = m ? [m[1] ?? m[3] ?? m[5]!, m[2] ?? m[4] ?? m[6]!].map((x) => where(x)) : [];
    return a && b ? { is: 'ice', where: a, to: b } : { is: 'ice', where: where(), to: null };
  }
  if (SHADOW.test(s) && (HOUSE.test(s) || WHEN.test(s) || /\d/.test(s))) {
    const floors = value(new RegExp(`${NUMBER.source}\\s*-?\\s*(?:этаж|қабат|floor|stor)`, 'iu').exec(s));
    const metres = value(new RegExp(`${NUMBER.source}\\s*-?\\s*(?:м(?!\\p{L})|метр|m(?!\\p{L})|met)`, 'iu').exec(s));
    const clock = /(?:^|\s)(?:в|at|сағат)\s*(\d{1,2})(?::(\d\d))?(?!\s*(?:м|m|этаж|қабат|floor))/iu.exec(s);
    const hour = clock ? Number(clock[1]) + Number(clock[2] ?? 0) / 60 : null;
    return { is: 'shadow', where: where(), height: metres ?? (floors ? floors * 3 : null), hour: hour !== null && hour < 24 ? hour : null, day: dayIn(s) ?? 0 };
  }
  const [set, rise] = [SET.test(s), RISE.test(s)];
  const bare = /^(?:закат|рассвет|восход|sunset|sunrise|күн(?:нің)? (?:бату|шығу))/iu.test(s);
  if (LENGTH.test(s) || ((set || rise) && (WHEN.test(s) || bare))) return { is: 'sun', where: where(), what: set === rise ? 'both' : set ? 'set' : 'rise', day: dayIn(s) ?? 0 };
  if (RAIN.test(s) && (HOW_LONG.test(s) || (ENDS.test(s) && (WHEN.test(s) || /скоро|soon|жақында/i.test(s))))) return { is: 'until', where: where() };
  const tool = CRANE.test(s) ? 'crane' : DRONE.test(s) ? 'drone' : null;
  if ((CALM.test(s) && (tool || WHEN.test(s) || /окно|window/i.test(s))) || (tool && MAY.test(s) && !/(?<!\p{L})(?:где|қайда|where)(?!\p{L})/iu.test(s))) {
    const limit = value(/(\d+(?:[.,]\d+)?)\s*(?:м\/с|m\/s|метр\p{L}* в секунду)/iu.exec(s));
    return { is: 'calm', where: where(), tool, limit: limit && limit <= 40 ? limit : null, day: dayIn(s) };
  }
  const work = WORK.test(s);
  if (BEST.test(s) && DAY.test(s) && (work || TRIP.test(s)) && !/(?<!\p{L})(?:где|куда|қайда|where)(?!\p{L})/iu.test(s)) return { is: 'best', where: where(), for: work ? 'work' : 'trip' };
  if (AIR.test(s) && ADVICE.test(s)) return { is: 'air', where: where() };
  return null;
}
