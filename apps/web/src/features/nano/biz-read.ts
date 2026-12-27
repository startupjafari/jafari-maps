import { KINDS, type Site } from './site-kinds';

/* What is asked of branches: the zones of them, where they take clients from each other, where there are none, rivals, managers, a warehouse, a closing, sales by district. Without the network. */

interface Common {
  /** A network by its name on the map, not the places of the user. */
  net: string | null;
  town: string | null;
  km: number | null;
  minutes: number | null;
  roads: boolean;
}
export type BizAsk = Common &
  (
    | { do: 'compare'; places: string[]; kind: Site | null }
    | { do: 'zones' | 'overlap' | 'gaps' | 'depot' | 'sales' }
    | { do: 'rivals'; kind: Site | null }
    | { do: 'split'; into: number | null; by: 'people' | 'points' }
    /** `which`: as it is called; `null`: to be chosen. */
    | { do: 'close'; which: string | null }
  );

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}_])';
const any = (s: string, flags = 'iu') => new RegExp(`${L}(?:${s})${R}`, flags);

const POINTS = 'филиал\\p{L}*|магазин\\p{L}*|точ(?:к|ек)\\p{L}*|отделени\\p{L}*|аптек\\p{L}*|салон\\p{L}*|кофе\\p{L}*|офис\\p{L}*|склад\\p{L}*|пункт\\p{L}*|объект\\p{L}*|сет(?:ь|и|ью)|дүкен\\p{L}*|бөлімше\\p{L}*|нүкте\\p{L}*|дәріхана\\p{L}*|branch(?:es)?|stores?|shops?|outlets?|locations?|offices?|pharmac(?:y|ies)';
const OURS = 'наш\\p{L}*|мо(?:и|их|им|ими|й|я|е|его|ей|ём|ем|ему|ю)|у\\s+(?:нас|меня)|мы|біз\\p{L}*|менің|our|ours|my|we';
const ABOUT = any(`${POINTS}|${OURS}`);

/** Another meaning of the same words. */
const OTHERS = any('антенн\\p{L}*|вышк\\p{L}*|мачт\\p{L}*|сигнал\\p{L}*|мгц|ггц|mhz|ghz|радио\\p{L}*|спутник\\p{L}*|антенна\\p{L}*|тепловиз\\p{L}*|пожар\\p{L}*|ураган\\p{L}*|землетряс\\p{L}*|наводнен\\p{L}*|өрт\\p{L}*|дауыл\\p{L}*|fires?|storms?|hurricanes?|earthquakes?|wind|дорог\\s+закры\\p{L}*|перекры\\p{L}*');

/** "Where rivals are few" is a wish for a new place, which is asked elsewhere; it is no request to show them. */
const NEW = any('откры(?:ть|вать)|построить|запустить|аш(?:у|қы|пақ|са|амын|айын)\\p{L}*|(?:to|of|about)\\s+(?:open|start|launch)\\p{L}*|opening');
const FEW = any('(?:мало|нет|без|меньше|поменьше|минимум\\p{L}*|низк\\p{L}*)\\s+(?:\\p{L}+\\s+)?конкур\\p{L}*|конкур\\p{L}*\\s+(?:\\p{L}+\\s+)?(?:мало|нет|меньше|поменьше|низк\\p{L}*)|бәсеке\\p{L}*\\s+(?:аз|жоқ|төмен|көп\\s+емес)|(?:not\\s+many|few(?:er|est)?|no|little|less|low|without|not\\s+much|any)\\s+(?:\\p{L}+\\s+)?(?:compet\\p{L}*|rivals?)', 'giu');

const TESTS: readonly [BizAsk['do'], (s: string) => boolean][] = [
  ['compare', (s) => any('сравни(?:ть|те)?|сопостав\\p{L}*|какой\\s+(?:из\\s+)?(?:адрес|мест)\\p{L}*\\s+лучше|как(?:ой|ие)\\s+адрес\\p{L}*|салыстыр\\p{L}*|қай\\s+мекенжай\\p{L}*|compare|which\\s+(?:address|location|site)').test(s) && any('адрес\\p{L}*|помещени\\p{L}*|локаци\\p{L}*|мест(?:о|а)\\s+под|мекенжай\\p{L}*|address(?:es)?|locations?|premises|sites?').test(s)],
  ['sales', (s) => SALES.test(s) && PER.test(s)],
  ['close', (s) => any('(?:если|что\\s+(?:будет|изменится)|кто|сколько).*закр(?:ыть|оем|ою|оют|ыли|ылся|оется|ытии)|закр(?:ыть|оем|ытие|ытии)|(?:if|what|when).*clos(?:e|es|ed|ing)|clos(?:e|ing)|жап(?:са|сақ|сам|қанда)\\p{L}*|жабыл(?:са|ған)\\p{L}*').test(s) && any(POINTS).test(s) && any('если|что\\s+(?:будет|изменится)|кто|сколько|последстви\\p{L}*|if|what\\s+happens|жап\\p{L}*|жабыл\\p{L}*').test(s)],
  ['depot', (s) => any('склад\\p{L}*|распределительн\\p{L}*\\s+центр\\p{L}*|логистическ\\p{L}*\\s+центр\\p{L}*|хаб\\p{L}*|рц|қойма\\p{L}*|warehouse|depot|distribution\\s+cent(?:er|re)').test(s) && any('где|куда|лучше|место|қайда|қай\\s+жер\\p{L}*|where|best|place').test(s) && any('постав\\p{L}*|размест\\p{L}*|разме(?:ст|щ)\\p{L}*|откр\\p{L}*|постро\\p{L}*|построить|располож\\p{L}*|сдела\\p{L}*|нуж\\p{L}*|место\\s+для|қою|сал\\p{L}*|аш\\p{L}*|орналас\\p{L}*|put|place|open|build|locate|have|be|should').test(s)],
  ['split', (s) => any('подел\\p{L}*|дел[её]ж\\p{L}*|раздел\\p{L}*|распредел\\p{L}*|разбе\\p{L}*|разбить|разбей|бөл\\p{L}*|split|divide|share\\s+out|assign').test(s) && any('менеджер\\p{L}*|территори\\p{L}*|торгов\\p{L}*\\s+(?:представител|агент)\\p{L}*|торгпред\\p{L}*|агент\\p{L}*|курьер\\p{L}*|супервайзер\\p{L}*|аумақ\\p{L}*|аумағ\\p{L}*|өкіл\\p{L}*|managers?|territor(?:y|ies)|(?:sales\\s+)?reps?|agents?|couriers?').test(s)],
  ['overlap', (s) => any('отнима\\p{L}*|отбира\\p{L}*|каннибал\\p{L}*|переманива\\p{L}*|мешают\\s+друг|конкурир\\p{L}*\\s+(?:между|друг)\\p{L}*|пересека\\p{L}*|пересечени\\p{L}*|перекрыва\\p{L}*|тартып\\p{L}*|қабаттас\\p{L}*|қиылыс\\p{L}*|cannibal\\p{L}*|overlap\\p{L}*|compet\\p{L}*\\s+with\\s+each|(?:take|steal)\\p{L}*\\s+(?:clients|customers)').test(s) && any(`${POINTS}|${OURS}|зон\\p{L}*\\s+охват\\p{L}*`).test(s)],
  ['gaps', (s) => any('(?:где|в\\s+каких\\s+\\p{L}+)\\s+(?:у\\s+нас\\s+)?нет\\s+(?:покрыт|охват|наш|филиал|магазин|точ|отделен)\\p{L}*|где\\s+(?:мы\\s+не|у\\s+нас\\s+(?:нет|пусто|дыр)|нас\\s+нет|не\\s*хватает\\s+(?:наш|филиал|магазин|точ))\\p{L}*|без\\s+(?:нашего\\s+)?(?:покрыти|охват)\\p{L}*|не\\s*(?:охвачен|покрыт)\\p{L}*|бел(?:ые|ых)\\s+пятн\\p{L}*|пробел\\p{L}*\\s+в\\s+(?:покрыт|охват)\\p{L}*|қамтылмаған\\p{L}*|(?:филиал|дүкен|бөлімше)\\p{L}*\\s+(?:жоқ|жетпейтін)\\p{L}*|біз\\s+жоқ\\p{L}*|not\\s+covered|uncovered|no\\s+coverage|coverage\\s+gaps?|gaps?\\s+in\\s+(?:our\\s+)?coverage|where\\s+(?:do\\s+)?we\\s+(?:have\\s+no|are\\s+not|don.t\\s+have|lack)|where\\s+(?:are\\s+there\\s+)?no\\s+(?:branches|stores|shops)').test(s)],
  ['rivals', (s) => any('конкурент\\p{L}*|бәсекелес\\p{L}*|competitors?|rivals?').test(s) || (any('сет(?:ь|и|ью)|желі\\p{L}*|chain|network').test(s) && any('покажи|карта|где|все|всю|көрсет\\p{L}*|қайда|show|map|where|all').test(s) && !!netOf(s))],
  ['zones', (s) => any('зон\\p{L}*\\s+(?:охват|обслуживани|покрыти|доставк|влияни|притяжени)\\p{L}*|(?:охват|покрыти)\\p{L}*|сколько\\s+(?:жител|люд|населени)\\p{L}*\\s+(?:охватыва|обслужива|жив\\p{L}*\\s+(?:рядом|около|возле|вокруг)\\s+(?:с\\s+)?(?:наш|мо|филиал|магазин))\\p{L}*|қамту\\s+(?:аймағ|аймақ)\\p{L}*|қызмет\\s+көрсету\\s+(?:аймағ|аймақ)\\p{L}*|catchment(?:\\s+areas?)?|(?:service|trade|delivery)\\s+(?:areas?|zones?)|coverage(?:\\s+(?:zones?|areas?))?').test(s) && (ABOUT.test(s) || !!netOf(s))],
];
const SALES = any('продаж\\p{L}*|выручк\\p{L}*|оборот\\p{L}*|прибыл\\p{L}*|доход\\p{L}*|заказ\\p{L}*|сату\\p{L}*|сатыл\\p{L}*|табыс\\p{L}*|түсім\\p{L}*|sales|revenue|turnover|profit|orders|income');
const PER = any('на\\s+(?:(?:одного|каждого|1|1000|тысячу)\\s+)?(?:жител|человек|душ|люд)\\p{L}*|по\\s+район\\p{L}*|тұрғын\\p{L}*\\s+шаққанда\\p{L}*|жан\\s+басына\\p{L}*|аудан\\p{L}*\\s+бойынша|per\\s+(?:capita|person|resident|inhabitant|head)|by\\s+districts?|per\\s+district');

const UP = 'A-ZА-ЯЁӘҒҚҢӨҰҮҺІ';
/** Written with a capital inside the phrase, or in quotes. */
const NAME = `[${UP}][\\p{L}\\p{N}&'’.+-]*(?:\\s+[${UP}\\d][\\p{L}\\p{N}&'’.+-]*)*`;
function netOf(s: string): string | null {
  const quoted = /[«"“„]([^»"”“]{2,60})[»"”“]/u.exec(s)?.[1];
  if (quoted) return quoted.trim();
  const m = new RegExp(`${L}(?:сет(?:ь|и|ью)|chain|network|конкурент(?:ы|ов|а)?|competitors?|rivals?|магазин(?:ов|ы|а)|филиал(?:ов|ы|а)|аптек[иа]?|отделени[йяе]|branches\\s+of|stores\\s+of|shops\\s+of|зон\\p{L}*\\s+охвата|покрыти[ея]|(?:catchment|coverage|service)(?:\\s+(?:area|zone)s?)?\\s+of)\\s*[:—-]?\\s+(?:магазинов\\s+|аптек\\s+|кофеен\\s+|of\\s+)?(${NAME})`, 'u').exec(s) ?? new RegExp(`(${NAME})\\s+(?:желі|дүкен|филиал|дәріхана|магазин|branches|stores|shops|chain)\\p{L}*`, 'u').exec(s);
  const name = m?.[1]?.replace(/[.,;:]+$/, '');
  if (!name) return null;
  // The first word of a phrase has a capital anyway; a town is not a network.
  return s.trimStart().startsWith(name) && /^(?:Покажи|Где|Карта|Show|Where|Map|What|Which|Our|My|Наши|Мои|Зона|Біздің|Менің|Compare|Split|Қай|Барлық|Осы)/u.test(name) ? null : /^[\p{L}-]+(?:дағы|дегі|тағы|тегі|да|де|та|те)$/u.test(name) && s.trimStart().startsWith(name) ? null : name;
}
function townOf(s: string, net: string | null): string | null {
  const rest = net ? s.replace(net, ' ') : s;
  return (
    new RegExp(`${L}(?:в|во|по|in|across)\\s+(?:город\\p{L}*\\s+|city\\s+of\\s+)?(${NAME})`, 'u').exec(rest)?.[1]?.replace(/[.,;:]+$/, '') ??
    new RegExp(`${L}(?:раздели|подели|разбей|split|divide|share\\s+out)\\s+(${NAME})`, 'iu').exec(rest)?.[1]?.replace(/^\p{Ll}.*$/u, '').trim().match(new RegExp(`^${NAME}`, 'u'))?.[0] ??
    new RegExp(`${L}([${UP}][\\p{L}-]+?)(?:дағы|дегі|тағы|тегі|да|де|та|те)${R}`, 'u').exec(rest)?.[1] ??
    null
  );
}
const num = (r: RegExp, s: string) => {
  const m = r.exec(s);
  return m ? Number(m[1]!.replace(',', '.')) : null;
};
const WORDS: readonly [RegExp, number][] = [[any('дво(?:е|их|им)|двух|двумя|два|екі|two'), 2], [any('тро(?:е|их|им)|тр(?:и|ёх|ех|емя)|үш|three'), 3], [any('четвер(?:о|ых|ым)|четыр\\p{L}*|төрт|four'), 4], [any('пятер(?:о|ых|ым)|пят(?:ь|и)|бес|five'), 5], [any('шест(?:ь|и)|алты|six'), 6], [any('сем(?:ь|и)|жеті|seven'), 7]];
const siteOf = (s: string): Site | null => (Object.keys(KINDS) as Site[]).find((k) => any(KINDS[k].words).test(s)) ?? null;

const FOR = `${L}(?:под|для|for)\\s+(?:a\\s+|an\\s+)?(?:нов\\p{L}+\\s+)?[\\p{L}-]+`;
/** "…Толе би 5 под кофейню в Алматы": what the place is for and the town are said after the last address. */
const LAST = new RegExp(`(?:\\s+(?:${FOR}|${L}(?:в|in)\\s+(?:город\\p{L}*\\s+)?${NAME}))+\\s*[?!.]*$`, 'u');
/** "Абая 10; Сатпаева 22 и Толе би 5". */
function addressesOf(s: string): string[] {
  const tail = s.includes(':') ? s.slice(s.indexOf(':') + 1).replace(LAST, '') : s.replace(LAST, '')
    .replace(any('сравни(?:ть|те)?|сопоставь(?:те)?|салыстыр\\p{L}*|compare|какой|из|адрес\\p{L}*|мекенжай\\p{L}*|address(?:es)?|лучше|locations?|the|sites?|помещени\\p{L}*|локаци\\p{L}*|мест(?:о|а)|несколько|эти|осы|these|which|is|better|қай|жақсы|between', 'giu'), ' ')
    .replace(new RegExp(FOR, 'giu'), ' ');
  return tail
    .split(/[;\n]|\s+(?:или|against|vs\.?|немесе|or)\s+|(?<=\d[\p{L}/\d-]*)\s*(?:,\s*(?:и\s+|and\s+|және\s+)?(?=\p{L})|\s(?:и|and|және|мен|пен)\s+(?=\p{L}))/iu)
    .map((x) => x.replace(/^[\s,.:?!—-]+|[\s,.:?!—-]+$/g, '').replace(/\s+/g, ' '))
    .filter((x) => x.length > 2 && /\p{L}/u.test(x) && (s.includes(':') || /\d/.test(x)));
}

export function readBizText(text: string): BizAsk | null {
  const s = text.normalize('NFC').trim();
  if (s.length > 1000 || OTHERS.test(s)) return null;
  const asked = NEW.test(s) ? s.replace(FEW, ' ') : s;
  const kind = TESTS.find(([, test]) => test(asked))?.[0];
  if (!kind) return null;
  const net = kind === 'compare' || kind === 'sales' ? null : netOf(s);
  const common: Common = {
    net,
    town: kind !== 'compare' ? townOf(s, net) : (new RegExp(`${L}(?:в|in)\\s+(?:город\\p{L}*\\s+)?(${NAME})\\s*(?:$|[:?!.]|(?=${FOR}))`, 'u').exec(s)?.[1]?.replace(/[.,;:]+$/, '') ?? null),
    km: num(/(\d+(?:[.,]\d+)?)\s*(?:км|km|шақырым)/iu, s) ?? ((m) => (m === null ? null : m / 1000))(num(/(\d+)\s*(?:м|метр\p{L}*|m|met(?:er|re)s?)(?![\p{L}])/iu, s)),
    minutes: num(/(\d+)\s*-?\s*(?:минут\p{L}*|мин|minutes?|min)(?![\p{L}])/iu, s),
    roads: any('по\\s+дорог\\p{L}*|на\\s+машин\\p{L}*|жолмен|by\\s+(?:road|car)|along\\s+roads').test(s),
  };
  if (common.minutes !== null) common.roads = true;
  switch (kind) {
    case 'compare': {
      const places = addressesOf(s);
      return { do: kind, ...common, places, kind: siteOf(s.split(':')[0]!) ?? siteOf(LAST.exec(s)?.[0] ?? '') };
    }
    case 'rivals':
      return { do: kind, ...common, kind: net ? null : siteOf(s) };
    case 'split':
      return { do: kind, ...common, into: num(/(?:на|между|в|into|among|between)?\s*(\d+)/iu, s.replace(/\d+(?:[.,]\d+)?\s*(?:км|km|мин|min)\p{L}*/giu, '')) ?? WORDS.find(([r]) => r.test(s))?.[1] ?? null, by: any('жител\\p{L}*|населени\\p{L}*|люд(?:и|ям|ей)|тұрғын\\p{L}*|халық\\p{L}*|population|people|residents').test(s) ? 'people' : 'points' };
    case 'close': {
      const quoted = /[«"“„]([^»"”“]{1,80})[»"”“]/u.exec(s)?.[1];
      const named = new RegExp(`(?:филиал|магазин|точку|отделение|аптеку|салон|офис|branch|store|shop)\\s+(?:на\\s+|по\\s+|at\\s+|on\\s+)?((?:[${UP}\\d])[^?!.,]*)`, 'u').exec(s)?.[1] ?? new RegExp(`(${NAME})\\s+(?:филиал|дүкен|бөлімше|branch|store|shop)`, 'u').exec(s)?.[1];
      const which = (quoted ?? named)?.trim() ?? null;
      return { do: kind, ...common, net: null, town: null, which: which && !/^(?:Если|Что|Кто|Сколько|What|If|Who|Our|The)$/u.test(which) ? which : null };
    }
    default:
      return { do: kind, ...common };
  }
}
