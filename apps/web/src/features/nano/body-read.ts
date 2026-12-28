import type { LngLat } from '@jafari/maps';
import { parsePlace } from '../planet/geo';
import { bases, fold } from './names';
import { MONTHS } from './tell';

/*
 * What is asked of the map of another body, read by rules in three languages: the same first step as on the Earth. Only the words are looked
 * at here, no data and no network. What the rules do not know goes to the model and to the encyclopedia (body-run.ts).
 */

export type FactKey = 'diameter' | 'depth' | 'height' | 'age' | 'composition' | 'area' | 'iron' | 'titanium' | 'temperature' | 'gravity' | 'hydrogen' | 'light' | 'ice';
export type Group = 'imagery' | 'relief' | 'geology' | 'minerals' | 'ice' | 'hydrogen' | 'temperature' | 'gravity' | 'light';
export interface LayerWish {
  group: Group;
  /** Which of the group: by day or by night, titanium or iron, eternal shadow, an index instead of signs. */
  kinds: readonly ('day' | 'night' | 'iron' | 'titanium' | 'shadow' | 'index')[];
}
export interface MissionName {
  stem: string;
  number: number | null;
}
export interface MissionFilter {
  /** Words of the sources: "USSR", "NASA" … */
  operators: readonly string[] | null;
  crewed: boolean;
  rovers: boolean;
  year: number | null;
  end: 'first' | 'last' | null;
}
/** `null`: "here", "its": what was shown last, or the middle of the map. */
type Name = string | null;

export type BodyAsk =
  | { do: 'skills' | 'hello' | 'thanks' | 'clear' | 'reset' | 'phase' | 'orbits' | 'weather-none' }
  | { do: 'earthly'; way: boolean; places: string[] }
  | { do: 'layers'; on: boolean; lasting: boolean; list: LayerWish[]; place: Name | undefined }
  | { do: 'look'; look: 'picture' | 'relief' }
  | { do: 'side'; side: 'near' | 'far' | 'north' | 'south' }
  | { do: 'mission'; mission: MissionName }
  | { do: 'missions'; on: boolean; filter: MissionFilter }
  | { do: 'tracks'; on: boolean; mission: MissionName | null }
  | { do: 'when'; what: 'full' | 'new' }
  | { do: 'light'; place: Name; at: number | null; now: boolean }
  | { do: 'sun'; on: boolean }
  | { do: 'flat'; flat: boolean }
  | { do: 'heights'; times: number }
  | { do: 'flight'; place: Name; round: boolean }
  | { do: 'earth'; place: Name }
  | { do: 'fact'; facts: FactKey[]; place: Name; kinds: LayerWish['kinds'] }
  | { do: 'distance'; places: Name[] }
  | { do: 'compare'; places: string[] }
  /** `by`: `null` when the data have no number for it, as for "the oldest". */
  | { do: 'rank'; by: 'diameter_m' | 'depth_m' | 'height_m' | null; class: string; least: boolean }
  | { do: 'count'; class: string | null }
  | { do: 'weather'; place: string }
  /** `sure`: they ask to see it; otherwise it may be only words. */
  | { do: 'place'; places: string[]; sure: boolean };

const w = (list: string) => new RegExp(`(?<![\\p{L}\\p{N}])(?:${list})(?![\\p{L}])`, 'iu');
const g = (r: RegExp) => new RegExp(r.source, 'giu');
const low = (s: string) => s.toLowerCase().replace(/ё/g, 'е').replace(/[«»“”„"]/g, ' ').replace(/\s+/g, ' ').trim();

// ------------------------------------------------------------------- names --

/** Seas are called by translated names everywhere; the nomenclature has them in Latin. Their words are also those of weather, so they are taken out first. */
const SEAS: readonly [string, string, string, string][] = [
  ['Mare Tranquillitatis', 'спокойстви\\p{L}+', 'tranquill?ity', 'тыныштық'],
  ['Mare Serenitatis', 'ясност\\p{L}+', 'serenity', 'айқындық|ашықтық'],
  ['Mare Imbrium', 'дожд\\p{L}+', 'showers|rains', 'жаңбыр\\p{L}*'],
  ['Mare Crisium', 'кризис\\p{L}+|опасност\\p{L}+', 'crises|crisis', 'дағдарыс\\p{L}*'],
  ['Mare Fecunditatis', 'изобили\\p{L}+|плодороди\\p{L}+', 'fecundity|fertility', 'молшылық'],
  ['Mare Nectaris', 'нектар\\p{L}*', 'nectar', 'шырын|нектар'],
  ['Mare Humorum', 'влажност\\p{L}+', 'moisture', 'ылғал\\p{L}*'],
  ['Mare Nubium', 'облак\\p{L}+', 'clouds', 'бұлт\\p{L}*'],
  ['Mare Cognitum', 'познанн\\p{L}+', 'known|that has become known', 'танылған'],
  ['Mare Frigoris', 'холод\\p{L}*', 'cold', 'суық|салқын'],
  ['Mare Vaporum', 'паров', 'vapou?rs', 'бу'],
  ['Mare Orientale', 'восточн\\p{L}+', 'eastern', 'шығыс'],
  ['Mare Moscoviense', 'москв\\p{L}+|московск\\p{L}+', 'moscow|muscovy', 'мәскеу'],
  ['Mare Ingenii', 'мечт\\p{L}+', 'cleverness|ingenuity', 'арман'],
  ['Mare Smythii', 'смита', "smyth(?:'?s)?", 'смит'],
  ['Mare Marginis', 'краев\\p{L}+', 'edge', 'шеткі'],
  ['Mare Australe', 'южно\\p{L}+', 'southern', 'оңтүстік'],
  ['Mare Insularum', 'остров\\p{L}+', 'islands', 'аралдар'],
  ['Mare Undarum', 'волн', 'waves', 'толқын\\p{L}*'],
  ['Mare Spumans', 'пены', 'foam', 'көбік'],
  ['Mare Humboldtianum', 'гумбольдта', "humboldt(?:'?s)?", 'гумбольдт'],
];
const PLAIN: readonly [string, RegExp][] = [
  ['Oceanus Procellarum', w('океан\\p{L}* бур\\p{L}+|ocean of storms|(?:дауыл\\p{L}*|боран\\p{L}*) мұхит\\p{L}*')],
  ['Sinus Iridum', w('залив\\p{L}* радуг\\p{L}*|bay of rainbows|кемпірқосақ шығанағы\\p{L}*')],
  ['Sinus Aestuum', w('залив\\p{L}* зноя|bay of billows')],
  ['Sinus Roris', w('залив\\p{L}* росы|bay of dew')],
  ['Sinus Medii', w('залив\\p{L}* центральн\\p{L}*|центральн\\p{L}* залив\\p{L}*|bay of the center')],
];
/** Latin names whose own words look like something else. */
const LATIN = w('(?:mare|oceanus|mons|montes|sinus|palus|lacus|vallis|rima|rimae|rupes|dorsum|dorsa|catena|promontorium|planitia)\\s+\\p{L}+');
const SEA = SEAS.map(([latin, ru, en, kk]): [string, RegExp] => [latin, w(`мор(?:е|я|ю|ем) (?:${ru})|(?:${ru.replace(/\\p\{L\}\+/g, '\\p{L}*')}) мор(?:е|я|ю|ем)|sea of (?:the )?(?:${en})|(?:${en}) sea|(?:${kk}) теңіз\\p{L}*`)]);

const HOLE = (i: number) => `\u{e000}${i}\u{e000}`;
/** Names that are plain already stand in the text as marks. */
function mask(text: string): { text: string; names: string[] } {
  const names: string[] = [];
  let out = text;
  const take = (name: string) => ` ${HOLE(names.push(name) - 1)} `;
  for (const [latin, re] of [...PLAIN, ...SEA]) out = out.replace(g(re), () => take(latin));
  out = out.replace(g(LATIN), (m) => take(m.replace(/(?:^|\s)\p{L}/gu, (c) => c.toUpperCase())));
  return { text: out.replace(/\s+/g, ' ').trim(), names };
}
/** Is a sea or a bay of the Moon named, in words that nothing on the Earth is called by? */
export const lunarSea = (text: string): string | null => [...PLAIN, ...SEA.filter(([l]) => !/Orientale|Australe|Humboldtianum|Frigoris/.test(l))].find(([, re]) => re.test(low(text)))?.[0] ?? null;

/** Words that are never a part of a name here. */
const VERBS = 'покаж\\p{L}*|показ\\p{L}*|лети\\p{L}*|полет\\p{L}*|полёт\\p{L}*|слета\\p{L}*|перейд\\p{L}*|открой\\p{L}*|найд\\p{L}*|найти|глян\\p{L}*|посмотр\\p{L}*|увид\\p{L}*|смотр\\p{L}*|давай\\p{L}*|хочу|хотел\\p{L}*|можно|можешь|расскаж\\p{L}*|скаж\\p{L}*|опиш\\p{L}*|узна\\p{L}*|приблиз\\p{L}*|включ\\p{L}*|добав\\p{L}*|пролет\\p{L}*|пронес\\p{L}*|облет\\p{L}*|сравн\\p{L}*|измер\\p{L}*|посчит\\p{L}*|наход\\p{L}+|расположен\\p{L}*|буд(?:ет|ут)|был[аои]?|есть|является|сделай|постав\\p{L}*|мне|нам|меня|я|ты|вы|мы'
  + '|show|see|look|fly|go|take|open|find|tell|describe|zoom|turn|switch|put|add|enable|compare|measure|want|would|like|can|could|let|lets|me|us|i|you|we|is|are|was|were|be|will|do|does|did|has|have|there|located|please|give'
  + '|көрсет\\p{L}*|ұш\\p{L}*|апар\\p{L}*|аш\\p{L}{0,3}|тап|табы\\p{L}*|айт\\p{L}*|қара\\p{L}{0,4}|қос\\p{L}{0,3}|салыстыр\\p{L}*|бер|берші|керек|болады|бар|екен|тұр';
const SMALL = 'и|а|но|в|во|на|с|со|у|о|об|обо|из|из-за|за|по|под|над|для|до|от|к|ко|при|про|ли|же|ну|вот|это|эт[аоиу]т?|этой|этого|этом|там|тут|здесь|туда|сюда|его|ее|их|него|нее|нем|ней|он|она|оно|они|то|тот|та|что|чем|чего|кто|где|куда|когда|как|как(?:ой|ая|ое|ие|ого|ой|ую|ом|их)|сколько|насколько|почему|какова|каков[оы]?|сейчас|сегодня|завтра|вчера|очень|самый|весь|вся|все|пожалуйста|место|места|месту|мест|точк\\p{L}*|район\\p{L}*|вокруг|около|рядом|между|лун[аыеу]|лунн\\p{L}+|кратер\\p{L}*|объект\\p{L}*|карт[аыеу]|данн\\p{L}*|находится|имеет|плиз|jafari|nano|нано|джафари'
  + '|a|an|the|of|on|in|at|to|from|for|and|or|with|by|over|above|around|near|it|its|this|that|these|those|here|there|what|which|how|when|where|who|why|much|many|now|today|tomorrow|yesterday|moon|moon\'s|lunar|crater|craters|crater\'s|place|point|area|object|map|some|any|between|about'
  + '|және|мен|бен|пен|ма|ме|ба|бе|па|пе|осы|мына|бұл|сол|ол|оның|онда|мұнда|осында|не|қай|қайда|қашан|қандай|қанша|қалай|неге|кім|қазір|бүгін|ертең|кеше|ай|айда|айдағы|айдың|айды|кратер\\p{L}*|жер|жерде|жерден|орын|туралы|үстінен|үстінде|арасында\\p{L}*|дейін\\p{L}*|картасы\\p{L}*|өтінемін';
/** Words of numbers, layers, light and the rest: they have been read before the name is looked for. */
const TOPICS = 'диаметр\\p{L}*|размер\\p{L}*|велик\\p{L}*|больш\\p{L}*|маленьк\\p{L}*|поперечник\\p{L}*|ширин\\p{L}*|широк\\p{L}*|глуб\\p{L}+|высот\\p{L}*|высок\\p{L}*|возраст\\p{L}*|лет|стар\\p{L}+|состав\\p{L}*|состоит|пород\\p{L}*|геолог\\p{L}*|площад\\p{L}*|желез\\p{L}*|титан\\p{L}*|минерал\\p{L}*|температур\\p{L}*|тепл\\p{L}*|жарк\\p{L}*|холодн\\p{L}*|градус\\p{L}*|дн[её]м|дневн\\p{L}*|дн[яю]|день|ночью|ночн\\p{L}*|ноч[ьи]|гравитац\\p{L}*|тяготен\\p{L}*|водород\\p{L}*|освещ\\p{L}*|свет\\p{L}*|солнц\\p{L}*|солнечн\\p{L}*|восход\\p{L}*|закат\\p{L}*|рассвет\\p{L}*|тен[ьи]|льд\\p{L}*|л[её]д|ледян\\p{L}*|водян\\p{L}*|вод[аы]|признак\\p{L}*|слой|слоя|слои|сло[её]в|рельеф\\p{L}*|снимо?к\\p{L}*|фото\\p{L}*|расстояни\\p{L}*|далеко|близко|километр\\p{L}*|км|метр\\p{L}*|посад\\p{L}*|сел[аи]?|мисси\\p{L}*|год[ау]?|январ\\p{L}*|феврал\\p{L}*|март[аеу]?|апрел\\p{L}*|ма[йяе]|июн\\p{L}*|июл\\p{L}*|август\\p{L}*|сентябр\\p{L}*|октябр\\p{L}*|ноябр\\p{L}*|декабр\\p{L}*|час\\p{L}*|земл[яеюи]\\p{L}*|небо|небе|погод\\p{L}*|вид|поверхност\\p{L}*'
  + '|diameter|size|big|large|small|wide|width|across|deep|depth|high|tall|height|elevation|old|age|composition|made|rocks?|geology|geological|area|iron|titanium|minerals?|temperature|warm|hot|cold|degrees|day|daytime|night|nighttime|gravity|hydrogen|light|lit|illumination|illuminated|sun|sunlight|sunrise|sunset|shadow|ice|water|signs?|layers?|relief|picture|image|distance|far|close|kilomet\\p{L}+|km|metres|meters|landing|landed|mission|year|january|february|march|april|may|june|july|august|september|october|november|december|hours?|earth|sky|weather|view|surface'
  + '|диаметрі\\p{L}*|көлем\\p{L}*|өлшем\\p{L}*|үлкен\\p{L}*|кіші\\p{L}*|терең\\p{L}*|тереңді\\p{L}*|биік\\p{L}*|жасы\\p{L}*|құрам\\p{L}*|тұрады|жыныс\\p{L}*|аудан\\p{L}*|темір\\p{L}*|температура\\p{L}*|жылы|ыстық|суық|күндіз\\p{L}*|түнде|түнгі|түн|күн|күні|күннің|гравитация\\p{L}*|сутег\\p{L}*|сутек|жарық\\p{L}*|шығ\\p{L}*|бат\\p{L}*|таң|көлеңке\\p{L}*|мұз\\p{L}*|су|белгі\\p{L}*|қабат\\p{L}*|бедер\\p{L}*|қашықтық\\p{L}*|шақырым|қонған|қонды|қону\\p{L}*|жыл\\p{L}*|қаңтар\\p{L}*|ақпан\\p{L}*|наурыз\\p{L}*|сәуір\\p{L}*|мамыр\\p{L}*|маусым\\p{L}*|шілде\\p{L}*|тамыз\\p{L}*|қыркүйек\\p{L}*|қазан\\p{L}*|қараша\\p{L}*|желтоқсан\\p{L}*|сағат\\p{L}*|жерді|жерге|аспан\\p{L}*|ауа|райы|көрініс\\p{L}*';
const DROP = new RegExp(`^(?:${VERBS}|${SMALL}|${TOPICS})$`, 'iu');
/** Small words that stand between two names. */
const CUT = /^(?:и|до|от|между|на|and|to|from|between|vs|versus|or|или|және|мен|бен|пен|дейін|арасы\p{L}*)$/iu;

/** What is left of the words when all that was read is taken away: names, in the order they were said. */
function namesIn({ text, names }: ReturnType<typeof mask>): string[] {
  const out: string[] = [];
  let now: string[] = [];
  const end = () => {
    if (now.length && now.some((x) => x.length > 1)) out.push(now.join(' '));
    now = [];
  };
  for (const part of text.split(/([,;:?!()—–]|\s-\s|\.(?=\s|$))/u)) {
    for (const raw of part.split(/\s+/)) {
      const hole = /\u{e000}(\d+)\u{e000}/u.exec(raw);
      const word = raw.replace(/^[.,'’]+|[.,'’]+$/g, '');
      if (hole) end(), out.push(names[Number(hole[1])]!);
      else if (!word || CUT.test(word) || DROP.test(word) || /^[\d.,:-]+$/.test(word)) end();
      // In Kazakh "Тихо мен Коперниктің": the ending is taken off when it is looked for.
      else now.push(word);
    }
    end();
  }
  return out.slice(0, 6);
}

/** The forms a name may stand in, the likeliest first: names decline, the index has them as they are. */
export function variants(name: string): string[] {
  const words = name.split(' ');
  const out = new Set([name]);
  const of = words.map((x) => (/^[\p{Script=Latin}'’]+$/u.test(x) ? [x, ...bases(fold(x)).slice(1)] : [x, ...bases(fold(x)).slice(1)]));
  if (words.length === 1) for (const x of of[0]!) out.add(x);
  else {
    // "Залива Радуги": only the first word is in another case; "Южного Полюса": both are.
    for (const x of of[0]!) out.add([x, ...words.slice(1)].join(' '));
    for (const x of of.at(-1)!) out.add([...words.slice(0, -1), x].join(' '));
  }
  return [...out].slice(0, 8);
}

// ---------------------------------------------------------------- missions --

const ONES = ['один|первый|one|first|бір|бірінші', 'два|второй|two|second|екі', 'три|third|three|үш', 'четыре|four|төрт', 'пять|five|бес', 'шесть|six|алты', 'семь|seven|жеті', 'восемь|eight|сегіз', 'девять|nine|тоғыз', 'десять|ten|он', 'одиннадцать|eleven|он бір', 'двенадцать|twelve|он екі', 'тринадцать|thirteen|он үш', 'четырнадцать|fourteen|он төрт', 'пятнадцать|fifteen|он бес', 'шестнадцать|sixteen|он алты', 'семнадцать|seventeen|он жеті'];
const NUMBERS = ONES.map((x) => new RegExp(`^[\\s-]*(?:${x})(?!\\p{L})`, 'iu'));
/** The number right after the name; longer words first: "он бір" is not "он". */
function numberAfter(text: string): number | null {
  const digits = /^[\s№#-]*(\d{1,2})(?!\d)/.exec(text);
  if (digits) return Number(digits[1]);
  for (let i = NUMBERS.length - 1; i >= 0; i--) if (NUMBERS[i]!.test(text)) return i + 1;
  return null;
}
/** As the data call them by id. `true`: without a number it is a word of its own. */
const CRAFT: readonly [string, string, boolean?][] = [
  ['apollo', 'ап+олл?он\\p{L}*|apollo|аполон\\p{L}*', true],
  ['lunokhod', 'луноход\\p{L}*|lunokhod', true],
  ['luna', 'лун[аеуы]|luna', true],
  ['surveyor', 'серве[йи]ер\\p{L}*|surveyor'],
  ['ranger', 'рейнджер\\p{L}*|ranger'],
  ['lunar-orbiter', 'лунар[\\s-]орбитер\\p{L}*|lunar orbiter'],
  ['change', "чан[ъь]?\\s?-?э\\p{L}*|chang\\s?['’]?\\s?-?e"],
  ['chandrayaan', 'чандраян\\p{L}*|chandrayaan'],
  ['yutu', 'юйту|yutu|нефритов\\p{L}+ за\\p{L}+'],
  ['pragyan', 'прагъян\\p{L}*|прагьян\\p{L}*|pragyan'],
  ['chandrayaan-2-vikram', 'викрам\\p{L}*|vikram'],
  ['lcross', 'lcross'], ['smart-1', 'smart(?:[\\s-]?1)?|смарт(?:[\\s-]?1)'], ['kaguya', 'кагуя|кагую|kaguya|selene'], ['ladee', 'ladee'], ['grail', 'grail'],
  ['beresheet', 'берешит\\p{L}*|beresheet'], ['longjiang-2', 'лунцзян\\p{L}*|longjiang'], ['hakuto-r', 'хакуто\\p{L}*|hakuto(?:-r)?'], ['slim', 'slim'],
  ['im-1-odysseus', 'одиссе[йяю]|odysseus|im-1'], ['im-2-athena', 'im-2|athena'], ['blue-ghost-1', 'blue ghost|блю гост'], ['falcon-9-2026', 'falcon 9|фалькон\\p{L}*'],
  ['lro', 'lro|лро|lunar reconnaissance orbiter'], ['danuri', 'данури|danuri|kplo'], ['hiten', 'хитен|hiten'],
];
const CRAFTS = CRAFT.map(([stem, list, bare]) => ({ stem, bare: !!bare, re: w(list) }));
/** Whose way goes over the sky, not over the ground. */
export const ORBITERS = new Set(['lro', 'danuri']);

export function missionIn(text: string): MissionName | null {
  const said = low(text);
  // "Чандраян-2 Викрам" is one craft of the data.
  for (const { stem, bare, re } of [...CRAFTS].sort((a, b) => Number(b.stem.includes('vikram')) - Number(a.stem.includes('vikram')))) {
    const m = re.exec(said);
    if (!m) continue;
    const number = /-\d/.test(stem) ? null : numberAfter(said.slice(m.index + m[0].length));
    // The Moon itself, and the crater Apollo.
    if (stem === 'luna' && (number === null || /(?:^|\s)(?:на|о|к)\s$/.test(said.slice(0, m.index)) || MONTHS.some((x) => x.test(said.slice(m.index))))) continue;
    if (bare && stem === 'apollo' && number === null && /кратер|crater/i.test(said)) continue;
    return { stem, number };
  }
  return null;
}
/** Is it a craft that went to the Moon and nowhere else? For a request on the map of the Earth. */
export const isLunarCraft = (m: MissionName) => !['ranger', 'chandrayaan-2-vikram', 'falcon-9-2026', 'im-1-odysseus', 'im-2-athena', 'smart-1', 'slim', 'lro'].includes(m.stem);

const OPERATORS: readonly [RegExp, readonly string[]][] = [
  [w('советск\\p{L}+|ссср|soviet|ussr|кеңес\\p{L}*|кеңестік'), ['USSR']],
  [w('росси\\p{L}+|russian?|роскосмос\\p{L}*|ресей\\p{L}*'), ['Roscosmos']],
  [w('американск\\p{L}+|сша|american?|us|usa|америка\\p{L}*|ақш\\p{L}*'), ['NASA', 'Intuitive Machines', 'Firefly Aerospace', 'SpaceX']],
  [w('nasa|наса'), ['NASA']],
  [w('китай\\p{L}*|китайск\\p{L}+|china|chinese|қытай\\p{L}*'), ['CNSA']],
  [w('инди\\p{L}+|india|indian|үнді\\p{L}*'), ['ISRO']],
  [w('япон\\p{L}+|japan|japanese|жапон\\p{L}*'), ['JAXA', 'ispace']],
  [w('израил\\p{L}+|israel\\p{L}*'), ['SpaceIL']],
  [w('европ\\p{L}+|european?|esa|еуропа\\p{L}*'), ['ESA']],
  [w('частн\\p{L}+|private|commercial|жеке'), ['SpaceIL', 'ispace', 'Intuitive Machines', 'Firefly Aerospace', 'SpaceX']],
];

// ------------------------------------------------------------------- dates --

const DAY = 86_400_000;
/** The moment that was named, ms; of the days without a year the next one. `null`: none was. */
export function momentIn(said: string, now = Date.now()): number | null {
  const text = low(said);
  const clock = /(?<!\d)([01]?\d|2[0-3])[:.]([0-5]\d)(?!\d|\.\d)/.exec(text);
  const hour = clock && !/\d[.]\d{1,2}[.]/.test(text) ? null : /(?:в|at|сағат)\s+(\d{1,2})\s*(?:час\p{L}*|o'?clock|:00|$)/iu.exec(text);
  const [h, m] = clock && clock[0].includes(':') ? [Number(clock[1]), Number(clock[2])] : hour && Number(hour[1]) < 24 ? [Number(hour[1]), 0] : [null, 0];
  const at = (y: number, mo: number, d: number) => {
    const t = new Date(y, mo, d, h ?? 12, m);
    return t.getMonth() === mo && t.getDate() === d ? t.getTime() : null;
  };
  const today = new Date(now);
  const days = (n: number) => at(...((x) => [x.getFullYear(), x.getMonth(), x.getDate()] as const)(new Date(now + n * DAY)));
  const iso = /(?<!\d)(\d{4})-(\d{2})-(\d{2})(?!\d)/.exec(text);
  if (iso) return at(Number(iso[1]), Number(iso[2]) - 1, Number(iso[3]));
  const next = (mo: number, d: number, y: number | null) => {
    if (y !== null) return at(y, mo, d);
    const t = at(today.getFullYear(), mo, d);
    const past = /(?<!\p{L})(?:был\p{L}*|was|were|болды|болған)(?!\p{L})/iu.test(text);
    return t !== null && t < now - DAY && !past ? at(today.getFullYear() + 1, mo, d) : t;
  };
  const dots = /(?<![\d.,])(\d{1,2})\.(\d{1,2})(?:\.(\d{4}))?(?![\d,°])/.exec(text);
  if (dots && Number(dots[2]) >= 1 && Number(dots[2]) <= 12 && Number(dots[1]) <= 31 && (dots[3] || /\.\d\d$/.test(dots[0]))) return next(Number(dots[2]) - 1, Number(dots[1]), dots[3] ? Number(dots[3]) : null);
  const month = MONTHS.findIndex((x) => x.test(said));
  if (month >= 0) {
    const word = MONTHS[month]!.exec(said)!;
    const [before, after] = [low(said.slice(0, word.index)), low(said.slice(word.index)).replace(/^\S+/, '')];
    const d = /(\d{1,2})(?:-?\p{L}{1,3})?\s*(?:of\s*)?$/u.exec(before) ?? /^\s*(\d{1,2})(?!\d)/.exec(after);
    const y = /(?<!\d)((?:19|20)\d\d)(?!\d)/.exec(text);
    return d ? next(month, Number(d[1]), y ? Number(y[1]) : null) : null;
  }
  const ahead = /(?:через|in|after)\s+(\d{1,3})\s*(час\p{L}*|hours?|дн\p{L}*|день|days?|недел\p{L}*|weeks?)|(\d{1,3})\s*(күн|апта|сағат)\p{L}*\s*(?:кейін|соң)/iu.exec(text);
  if (ahead) {
    const [n, unit] = [Number(ahead[1] ?? ahead[3]), (ahead[2] ?? ahead[4])!];
    return now + n * (/^(?:час|hour|сағат)/i.test(unit) ? DAY / 24 : /^(?:нед|week|апта)/i.test(unit) ? 7 * DAY : DAY);
  }
  if (w('послезавтра|day after tomorrow|бүрсігүні').test(text)) return days(2);
  if (w('завтра|tomorrow|ертең').test(text)) return days(1);
  if (w('вчера|yesterday|кеше').test(text)) return days(-1);
  return h !== null ? days(0) : null;
}

// ---------------------------------------------------------------- the rules --

const SKILLS = /^(?:что (?:ты )?(?:умеешь|можешь|знаешь)(?: (?:показать|делать|здесь|тут|на луне))*|что (?:тут |здесь )?можно (?:спросить|посмотреть|показать)|помощь|справка|примеры?|what can you do(?: here)?|what can i ask|help|examples?|не істей аласың|не білесің|не сұрауға болады|көмек)[?!. ]*$/i;
const HELLO = /^(?:привет\p{L}*|здравствуй\p{L}*|добр(?:ый|ое|ого) \p{L}+|hi|hello|hey|good (?:morning|day|evening)|с[әа]лем\p{L}*|сәлеметсі\p{L}*)(?: (?:jafari|nano|нано|there))*[!., ]*$/iu;
const THANKS = /^(?:спасибо\p{L}*|благодарю|thanks?(?: you)?|рахмет\p{L}*)(?: \p{L}+){0,2}[!., ]*$/iu;

const ON = w('включи\\p{L}*|добавь\\p{L}*|turn on|switch on|enable|add|қос\\p{L}{0,3}|іске қос\\p{L}*');
const OFF = w('выключи\\p{L}*|отключи\\p{L}*|убери\\p{L}*|убрать|скрой|спрячь|turn off|switch off|disable|hide|remove|clear|өшір\\p{L}*|сөндір\\p{L}*|алып таста\\p{L}*|жасыр\\p{L}*');
const SHOW = w('покажи\\p{L}*|показать|показывай|открой\\p{L}*|лети\\p{L}*|полетели|слетай|перейди|перейти|найди\\p{L}*|найти|приблизь\\p{L}*|хочу (?:увидеть|посмотреть|на|в|к|глянуть)|посмотреть|глянуть|show|fly|go to|take me|open|find|zoom|i want to see|көрсет\\p{L}*|ұш\\p{L}{0,4}|апар\\p{L}*|тап\\p{L}{0,3}|аш\\p{L}{0,3}');
const ASK = /\?|(?<!\p{L})(?:почему|зачем|отчего|кто|why|who|неге|кім|как (?:появил|образовал|возник|сделан)|откуда)(?!\p{L}{2})|(?<!\p{L})(?:расскажи|объясни|tell me|explain|айтып бер|түсіндір)(?!\p{L})/iu;
const TELL = w('расскаж\\p{L}*|опиш\\p{L}*|что (?:ты )?знаешь|tell me|describe|туралы (?:айт|баянда)\\p{L}*');
export const isQuestion = (text: string) => ASK.test(low(text));

const HERE = w('там|здесь|тут|его|ее|него|нее|нем|ней|он[аои]?|эт(?:от|ой|ого|ом|им|о) (?:кратер\\p{L}*|мест\\p{L}+|мор\\p{L}+|гор\\p{L}+|точк\\p{L}+)|этот|эту|это место|it|its|here|there|this(?: (?:crater|place|sea))?|that|оның|онда|осында|мұнда|осы(?: (?:жер|кратер)\\p{L}*)?|мына(?: жер\\p{L}*)?|сол(?: жер\\p{L}*)?');

const FACTS: readonly [FactKey, RegExp][] = [
  ['diameter', w('диаметр\\p{L}*|размер\\p{L}*|поперечник\\p{L}*|ширин[аыу]|какой ширины|насколько (?:он |она |оно )?(?:велик|больш|широк)\\p{L}*|велик ли|diameter|size|how (?:big|large|wide)|width|көлем\\p{L}*|өлшем\\p{L}*|қандай үлкен|қаншалықты үлкен|қанша үлкен|үлкендігі')],
  ['depth', w('глубин\\p{L}*|насколько (?:он |она )?глубок\\p{L}*|глубок(?:ий|ая|ое|о)? ли|depth|how deep|терең\\p{L}*')],
  ['height', w('высот[аыеу]|насколько (?:он |она )?высок\\p{L}*|height|elevation|how (?:high|tall)|биіктіг\\p{L}*|қандай биік|қаншалықты биік')],
  ['age', w('возраст\\p{L}*|сколько (?:ему|ей|им )?\\s?лет|когда (?:он |она )?(?:образовал|возник|появил)\\p{L}*|насколько (?:он |она )?стар\\p{L}*|age|how old|жасы\\p{L}*|неше жаста')],
  ['composition', w('состав\\p{L}*|из чего|пород[аыу]?|геологи\\p{L}*|composition|made of|what rocks?|geology|құрам\\p{L}*|неден (?:тұрады|жасалған)|жыныс\\p{L}*|геология\\p{L}*')],
  ['area', w('площад\\p{L}+|area|surface area|ауданы\\p{L}*')],
  ['iron', w('желез\\p{L}+|iron|feo|темір\\p{L}*')],
  ['titanium', w('титан\\p{L}*|titanium')],
  ['temperature', w('температур\\p{L}*|тепло|жарко|холодно|тепл[оа]|градус\\p{L}*|temperature|how (?:hot|cold|warm)|(?:hot|cold|warm)|суық|ыстық|жылы ма|қанша градус')],
  ['gravity', w('гравитаци\\p{L}*|гравитационн\\p{L}*|сил\\p{L}+ тяжести|тяготени\\p{L}*|gravity|ауырлық\\p{L}*')],
  ['hydrogen', w('водород\\p{L}*|hydrogen|сутег\\p{L}*|сутек')],
  ['light', w('сколько (?:там |здесь )?света|освещ[её]нност\\p{L}*|illumination|how much (?:sun)?light|жарықтан\\p{L}*')],
  ['ice', w('л[её]д|льд[аыоу]\\p{L}*|водян\\p{L}+|вода|воды|воду|ice|water|мұз\\p{L}*')],
];

const LAYERS: readonly [Group, RegExp][] = [
  ['temperature', w('температур\\p{L}*|теплов\\p{L}+ карт\\p{L}*|temperature|thermal(?: map)?|жылу карта\\p{L}*')],
  ['ice', w('л[её]д|льд\\p{L}+|ледян\\p{L}+|водян\\p{L}+ л[её]д|замерзш\\p{L}+ вод\\p{L}+|вода|воды|воду|(?:water )?ice|water|мұз\\p{L}*')],
  ['geology', w('геологи\\p{L}*|пород\\p{L}*|geology|geolog\\p{L}+|rocks?|геология\\p{L}*|жыныстар\\p{L}*')],
  ['minerals', w('минерал\\p{L}*|желез\\p{L}*|титан\\p{L}*|minerals?|iron|feo|titanium|темір\\p{L}*|полезны\\p{L}+ ископаем\\p{L}+|руд\\p{L}+')],
  ['hydrogen', w('водород\\p{L}*|hydrogen|сутег\\p{L}*|сутек\\p{L}*')],
  ['gravity', w('гравитаци\\p{L}*|тяготени\\p{L}*|gravity|гравитация\\p{L}*|ауырлық\\p{L}*')],
  ['light', w('освещ[её]нност\\p{L}*|вечн\\p{L}+ тен\\p{L}+|(?:сколько|карт\\p{L}+) света|солнечн\\p{L}+ свет\\p{L}* у полюс\\p{L}+|illumination|permanent(?:ly)? shadow\\p{L}*|жарықтан\\p{L}*|мәңгі көлеңке\\p{L}*')],
];
const kindsOf = (t: string): LayerWish['kinds'] => [
  ...(w('дн[её]м|дневн\\p{L}+|day(?:time)?|күндіз\\p{L}*').test(t) ? ['day' as const] : []),
  ...(w('ночью|ночн\\p{L}+|night(?:time)?|түнде|түнгі').test(t) ? ['night' as const] : []),
  ...(w('желез\\p{L}*|iron|feo|темір\\p{L}*').test(t) ? ['iron' as const] : []),
  ...(w('титан\\p{L}*|titanium').test(t) ? ['titanium' as const] : []),
  ...(w('тен[ьией]\\p{L}*|shadow\\p{L}*|көлеңке\\p{L}*').test(t) ? ['shadow' as const] : []),
  ...(w('индекс\\p{L}*|благоприятн\\p{L}+|вероятн\\p{L}+|index|favou?rab\\p{L}+|қолайлы\\p{L}*').test(t) ? ['index' as const] : []),
];
const wishes = (t: string): LayerWish[] => LAYERS.filter(([, re]) => re.test(t)).map(([group]) => ({ group, kinds: kindsOf(t) }));

const CLASSES: readonly [string, RegExp][] = [
  ['crater', w('кратер\\p{L}*|craters?|кратер\\p{L}*|воронк\\p{L}*|hole|basin')],
  ['mare', w('мор(?:е|я|ей)|seas?|maria|mare|теңіз\\p{L}*')],
  ['mons', w('гор[аыу]?|вершин\\p{L}*|mountains?|peaks?|тау\\p{L}{0,4}|шың\\p{L}*')],
  ['vallis', w('долин\\p{L}*|valleys?|алқап\\p{L}*|аңғар\\p{L}*')],
  ['rima', w('борозд\\p{L}*|трещин\\p{L}*|rilles?|жыра\\p{L}*')],
  ['lacus', w('озер\\p{L}*|озёр\\p{L}*|lakes?|көл(?:дер|і)?\\p{L}{0,3}')],
  ['sinus', w('залив\\p{L}*|bays?|шығана\\p{L}*')],
];
const classIn = (t: string) => CLASSES.find(([, re]) => re.test(t))?.[0] ?? null;

const MISSIONS = w('мисси[яийюе]\\p{L}*|посадк\\p{L}+|посадок|прилун\\p{L}+|высад\\p{L}+|(?:где|куда|что|кто) (?:уже )?(?:сад\\p{L}+|сел[аи]?|призем\\p{L}+)|аппарат\\p{L}*|станци\\p{L}+|луноход\\p{L}*|ровер\\p{L}*|астронавт\\p{L}*|космонавт\\p{L}*|landings?|landed|landing sites?|missions?|spacecraft|rovers?|astronauts?|миссия\\p{L}*|қон(?:у|ған|ды|ым)\\p{L}*|аппараттар\\p{L}*|астронавт\\p{L}*|ғарышкер\\p{L}*|айға (?:қон|түс)\\p{L}+');
const WAY = w('пут[ьией]\\p{L}*|маршрут\\p{L}*|трасс\\p{L}+|след[ы]?|следов|ехал\\p{L}*|ездил\\p{L}*|проехал\\p{L}*|ш[её]л|шли|ходил\\p{L}*|прош[её]?л\\p{L}*|пройден\\p{L}*|прогулк\\p{L}*|tracks?|traverses?|paths?|routes?|drove|driven|walk(?:ed|s)?|ways?|жол\\p{L}*|із(?:і|дер\\p{L}*)?|жүрген\\p{L}*');
const ORBIT = w('орбит\\p{L}+|на орбите|спутник\\p{L}* луны|orbit(?:s|ing|ers?)?|орбита\\p{L}*');

const EARTHLY = w('маршрут\\p{L}*|дорог\\p{L}*|пробк\\p{L}*|доехать|проехать|добраться|кафе|ресторан\\p{L}*|гостиниц\\p{L}*|отел\\p{L}+|аптек\\p{L}*|больниц\\p{L}*|магазин\\p{L}*|банк\\p{L}*|заправк\\p{L}*|поесть|самол[её]т\\p{L}*|рейс\\p{L}*|аэропорт\\p{L}*|корабл\\p{L}+|пожар\\p{L}*|ураган\\p{L}*|землетрясени\\p{L}*|население|населени\\p{L}+|город\\p{L}*|стран[аыеу]?|улиц\\p{L}*|адрес\\p{L}*|метро|вулкан\\p{L}*|камер\\p{L}*|чудес\\p{L}* света|traffic|directions|drive|restaurants?|cafes?|hotels?|pharmac\\p{L}+|hospitals?|shops?|banks?|fuel|gas station|planes?|aircraft|flights?|airports?|ships?|wildfires?|fires?|hurricanes?|earthquakes?|population|cit(?:y|ies)|countr(?:y|ies)|streets?|address|volcanoe?s?|cameras?|бағыт\\p{L}*|кептеліс\\p{L}*|мейрамхана\\p{L}*|қонақ үй\\p{L}*|дәріхана\\p{L}*|аурухана\\p{L}*|дүкен\\p{L}*|ұшақ\\p{L}*|әуежай\\p{L}*|кеме\\p{L}*|өрт\\p{L}*|дауыл\\p{L}*|жер сілкін\\p{L}*|халқы\\p{L}*|қала\\p{L}*|көше\\p{L}*|жанартау\\p{L}*|қалай барамын');
const ROAD = w('маршрут\\p{L}*|дорог\\p{L}*|доехать|проехать|добраться|route|directions|drive|бағыт\\p{L}*|қалай барамын');
const WEATHER = w('погод\\p{L}*|прогноз\\p{L}*|дожд\\p{L}*|снег\\p{L}*|ветер|ветр\\p{L}*|облачно\\p{L}*|воздух\\p{L}*|weather|forecast|rain|snow|wind|air|ауа райы\\p{L}*|жаңбыр\\p{L}*|қар|жел|ауа');

const EARTH_SEEN = /(?:посмотр\p{L}*|взгля\p{L}*|глян\p{L}*|вид\p{L}*|смотр\p{L}*)\s+(?:отсюда\s+|оттуда\s+)?на\s+земл[юе]|(?:видно|видна|видать|увидеть|где|где сейчас)\s+(?:ли\s+)?(?:отсюда\s+|оттуда\s+)?земл[яюи]|земл[яюеи]\s+(?:видна|видно|на небе|в небе|над горизонтом|с луны|отсюда)|(?:покажи|найди)\s+земл[юя]\s+(?:отсюда|оттуда|с луны|в небе|на небе|из|с|от)(?!\p{L})|look(?:ing)? (?:back )?at (?:the )?earth|(?:view of|see) (?:the )?earth|earth (?:from|in the sky|rise)|earthrise|восход земли|жерге қара\p{L}*|жер(?:ді)?\s+(?:осы жерден|айдан|аспанда\p{L}*)|жер көріне/iu;

const LIGHT = w('освещ[её]н\\p{L}*|как (?:он |она )?освещ\\p{L}+|свет(?:ит|ло|лее)|солнц\\p{L}+|восход\\p{L}*|восходит|взойд[её]т|рассвет\\p{L}*|закат\\p{L}*|зайд[её]т|день или ночь|ночь или день|темно|терминатор\\p{L}*|lit|sunlit|illuminated|lighting|sun|sunrise|sunset|dark|day or night|terminator|күн (?:шығ|бат|түс)\\p{L}*|таң (?:қашан )?ат\\p{L}*|жарықтандыр\\p{L}*|жарық па|күн қашан\\p{L}*|қараңғы ма|күн көзі\\p{L}*');
const TIMES = w('двойн\\p{L}+|вдвое|в два раза|в 2 раза|twice|double|2x|x2|екі есе\\p{L}*');
const THRICE = w('втрое|в три раза|в 3 раза|тройн\\p{L}+|three times|triple|3x|x3|максим\\p{L}+|үш есе\\p{L}*');

/** What has been read by the rules is not a name. */
const TAKEN = [
  OFF, ON, SHOW, HERE, LIGHT, ...FACTS.map(([, re]) => re), ...LAYERS.map(([, re]) => re),
  w('индекс\\p{L}*|благоприятн\\p{L}+|вероятн\\p{L}+|вечн\\p{L}+|постоянн\\p{L}+|index|permanent\\p{L}*|мәңгі|circle|fly ?over|flight|покружи\\p{L}*|айнал\\p{L}*|өт\\p{L}{0,3}|сравнение|comparison|алыс|қанша|қаншалықты|южн\\p{L}+ полюс\\p{L}*|северн\\p{L}+ полюс\\p{L}*|на небе|from|из'),
].map(g);

/** `null`: the rules do not know it. */
export function readOnBody(said: string, now = Date.now()): BodyAsk | null {
  const plain = said.trim().replace(/\s+/g, ' ');
  if (!plain) return null;
  if (SKILLS.test(plain)) return { do: 'skills' };
  if (HELLO.test(plain)) return { do: 'hello' };
  if (THANKS.test(plain)) return { do: 'thanks' };
  const point = parsePlace(plain.replace(new RegExp(`^(?:(?:${SHOW.source}|координат\\p{L}*|coordinates?|точк\\p{L}*|point|на|к|to|the)[\\s:]+)+`, 'iu'), ''));
  if (point) return { do: 'place', places: [coordinates(point)], sure: true };
  const masked = mask(low(plain));
  const t = masked.text;
  const names = () => namesIn({ text: TAKEN.reduce((x, re) => x.replace(re, ' '), t), names: masked.names });
  const here = HERE.test(t);
  const name = (): Name => names()[0] ?? null;
  const question = ASK.test(t);
  const show = SHOW.test(t);
  const [on, off] = [ON.test(t), OFF.test(t)];

  // ------------------------------------------------------ how the map looks --
  if (/^(?:верни\p{L}*|сделай|пусть будет)\s+(?:все\s+)?как\s+было|^как было|(?:сбрось|сбросить|reset)(?!\p{L})|put (?:it|everything) back|обычн\p{L}+ вид|as it was|бұрынғыдай|қалпына келтір/iu.test(t)) return { do: 'reset' };
  if (w('плоск\\p{L}+|на плоскост\\p{L}+|разверн\\p{L}+ карт\\p{L}+|flat|plane|2d|жазық карта\\p{L}*|тегіс карта\\p{L}*').test(t) && t.split(' ').length < 7) return { do: 'flat', flat: !off };
  if (w('глобус\\p{L}*|шаром|шар|globe|sphere|глобус\\p{L}*').test(t) && t.split(' ').length < 7) return { do: 'flat', flat: off };
  if (/(?:рельеф\p{L}*|гор[аыу]?|высот\p{L}*|relief|terrain|mountains?|heights?|бедер\p{L}*|тау\p{L}*)/iu.test(t) && (TIMES.test(t) || THRICE.test(t) || /(?:выше|сильнее|резче|усиль|увелич|подними|higher|stronger|exaggerat|raise|күшейт|биіктет|настоящ|обычн|natural|real|шынайы)/iu.test(t)) && !w('сам\\p{L}+|ең|\\p{L}+est').test(t) && !question)
    return { do: 'heights', times: /(?:настоящ|обычн|natural|real|шынайы)/iu.test(t) || off ? 1 : THRICE.test(t) ? 3 : 2 };
  if (/(?:свет солнца|солнечн\p{L}+ свет|тен[иь]|ночь|sunlight|shadows?|the night|күн жарығы\p{L}*|көлеңке\p{L}*)/iu.test(t) && (on || off) && !/вечн|permanent|мәңгі/iu.test(t)) return { do: 'sun', on };
  if (/(?:ровн\p{L}+ (?:свет|освещ\p{L}+)|освети\p{L}* (?:все|ровно|полностью)|без теней|even light|without shadows|біркелкі жарық)/iu.test(t)) return { do: 'sun', on: false };

  // ---------------------------------------------------------------- layers --
  if (off) {
    if (MISSIONS.test(t)) return { do: 'missions', on: false, filter: filterOf(t) };
    if (ORBIT.test(t)) return { do: 'orbits' };
    if (WAY.test(t)) return { do: 'tracks', on: false, mission: null };
    const list = wishes(t);
    if (/рельеф|высот|relief|heights|бедер|биіктік/iu.test(t)) list.push({ group: 'relief', kinds: [] });
    if (list.length) return { do: 'layers', on: false, lasting: true, list, place: undefined };
    if (/сло[йияе]|слоев|все|layers?|everything|all|қабат|бәрін/iu.test(t)) return { do: 'clear' };
  }
  const mission = missionIn(plain);
  const asksWhen = momentIn(plain, now);

  // -------------------------------------------------------------- missions --
  if (mission && ORBITERS.has(mission.stem)) return { do: 'orbits' };
  // "Расстояние от Аполлон-11 до Тихо" has more in it than a craft.
  const far = w('расстояни\\p{L}*|как далеко|далеко ли|сколько (?:километров|км)|distance|how far|қашықтық\\p{L}*|қанша (?:шақырым|км)|қаншалықты алыс').test(t);
  if (far) return { do: 'distance', places: pair(plain, names(), here) };
  if (WAY.test(t) && (mission || w('астронавт\\p{L}*|луноход\\p{L}*|ровер\\p{L}*|пройденн\\p{L}+|astronauts?|rovers?|астронавт\\p{L}*').test(t)) && !(mission && FACTS.some(([k, re]) => k !== 'ice' && re.test(t)))) return { do: 'tracks', on: true, mission: mission ?? (w('луноход\\p{L}*').test(t) ? { stem: 'lunokhod', number: null } : null) };
  if (ORBIT.test(t) && !question || (ORBIT.test(t) && /аппарат|спутник|кто|что|какие|craft|satellite|what|which|қандай/iu.test(t))) return { do: 'orbits' };

  // ---------------------------------------------------------------- the Sky --
  if (EARTH_SEEN.test(t)) return { do: 'earth', place: name() };
  if (/полнолуни|full moon|толық ай|ай толған/iu.test(t)) return { do: 'when', what: 'full' };
  if (/новолуни|new moon|жаңа ай|ай туған/iu.test(t)) return { do: 'when', what: 'new' };
  if (w('фаз[аыеу]|phases?|фаза\\p{L}*').test(t)) return { do: 'phase' };

  // ---------------------------------------------------------------- flights --
  if (w('пролет\\p{L}+|пролёт\\p{L}*|пронес\\p{L}+|пол[её]т\\p{L}* над|полетать|лети\\p{L}* над|лететь над|fly ?over|fly over|flyover|flight over|үстінен (?:ұш|өт)\\p{L}*|үстімен ұш\\p{L}*').test(t)) return { do: 'flight', place: name(), round: false };
  if (w('облет\\p{L}*|облёт\\p{L}*|вокруг|покружи\\p{L}*|circle|around|айналып ұш\\p{L}*|айнал\\p{L}*').test(t) && (show || w('облет\\p{L}*|облёт\\p{L}*|покружи\\p{L}*|circle|айналып ұш\\p{L}*').test(t)) && !question) return { do: 'flight', place: name(), round: true };

  const facts = FACTS.filter(([, re]) => re.test(t)).map(([k]) => k);
  // ------------------------------------------------- the largest and how many --
  if (w('сам(?:ый|ая|ое|ые|ую|ого|ой)|наибольш\\p{L}*|крупнейш\\p{L}*|высочайш\\p{L}*|глубочайш\\p{L}*|ең|largest|biggest|deepest|highest|tallest|smallest|widest|top \\d+').test(t) || /^топ/iu.test(t)) {
    const least = w('маленьк\\p{L}*|мал(?:ый|ая|ое|ые)|мелк\\p{L}*|smallest|кіші\\p{L}*').test(t);
    const by = /глуб|deep|терең/iu.test(t) ? 'depth_m' : /высок|высоч|high|tall|биік/iu.test(t) ? 'height_m' : least || /больш|крупн|широк|велик|larg|big|wid|top|топ|үлкен|ірі/iu.test(t) ? 'diameter_m' : null;
    const what = classIn(t);
    if (by || what) return { do: 'rank', by, class: what ?? (by === 'height_m' ? 'mons' : 'crater'), least };
  }
  if (w('сколько|how many|қанша|неше').test(t) && classIn(t) && !facts.length) return { do: 'count', class: classIn(t) };
  if (w('сравни\\p{L}*|сравнить|сравнение|что больше|что глубже|compare|comparison|versus|vs|which is (?:bigger|deeper|larger)|салыстыр\\p{L}*|қайсысы (?:үлкен|терең)').test(t)) {
    const list = names();
    if (list.length > 1) return { do: 'compare', places: list };
  }

  // --------------------------------------------------- one craft, or all of them --
  if (mission) return { do: 'mission', mission };
  if (MISSIONS.test(t) && !facts.includes('temperature')) {
    const f = filterOf(t);
    if (!question || f.operators || f.crewed || f.rovers || f.end || f.year || /где|куда|какие|кто|where|which|who|қайда|қандай|кім/iu.test(t)) return { do: 'missions', on: true, filter: f };
  }

  // ------------------------------------------------------------------ light --
  const list = names();
  const known = facts.length > 0;
  if (LIGHT.test(t) && !(known && facts.every((f) => f !== 'light') && asksWhen === null) || (asksWhen !== null && !known)) return { do: 'light', place: list[0] ?? null, at: asksWhen, now: w('сейчас|now|қазір|сегодня|today|бүгін').test(t) };

  // -------------------------------------------------------------- earthly things --
  if (EARTHLY.test(t)) return { do: 'earthly', way: ROAD.test(t), places: list };
  if (WEATHER.test(t)) return list.length ? { do: 'weather', place: list[0]! } : { do: 'weather-none' };

  // ------------------------------------------------------------ numbers and layers --
  const wish = wishes(t);
  if (known && (list.length || here) && !(on && wish.length)) {
    if (list.length > 1 && facts.length) return { do: 'compare', places: list };
    return { do: 'fact', facts, place: list[0] ?? null, kinds: kindsOf(t) };
  }
  if (wish.length && !list.length && (show || on || !question || /где|where|қайда/iu.test(t))) return { do: 'layers', on: true, lasting: on, list: wish, place: undefined };
  // "А глубина?" goes on about what was shown.
  if (known && !list.length && t.split(' ').length < 5) return { do: 'fact', facts, place: null, kinds: kindsOf(t) };
  if (!list.length && /(?<!\p{L})(?:снимо?к\p{L}*|фото\p{L}*|мозаик\p{L}*|спутник\p{L}*|picture|photo|imagery|satellite|сурет\p{L}*|түсірілім\p{L}*)(?!\p{L})/iu.test(t)) return { do: 'look', look: 'picture' };
  if (!list.length && /(?<!\p{L})(?:рельеф\p{L}*|карт\p{L}+ высот|высоты|relief|topograph\p{L}*|height map|бедер\p{L}*|биіктіктер\p{L}*)(?!\p{L})/iu.test(t)) return { do: 'look', look: 'relief' };

  // "Покажи моря": the largest of them.
  const cls = classIn(t);
  if (cls && !question && show && (!list.length || (list.length === 1 && !masked.names.length && !list[0]!.includes(' ') && classIn(list[0]!)))) return { do: 'rank', by: 'diameter_m', class: cls, least: false };

  // ------------------------------------------------------------------ places --
  const pole = /южн\p{L}+ полюс|south pole|оңтүстік полюс/iu.test(t) ? 'south' : /северн\p{L}+ полюс|north pole|солтүстік полюс/iu.test(t) ? 'north' : null;
  if (pole && !question) return { do: 'side', side: pole };
  if (!question && /(?:обратн|темн|невидим|дальн)\p{L}+ сторон|far side|dark side|арғы (?:бет|жақ)|көрінбейтін (?:бет|жақ)/iu.test(t)) return { do: 'side', side: 'far' };
  if (!question && /(?:видим|ближн)\p{L}+ сторон|near side|көрінетін (?:бет|жақ)|бергі (?:бет|жақ)/iu.test(t)) return { do: 'side', side: 'near' };
  if (list.length && (show || on || !question || TELL.test(t))) {
    // A long phrase that nobody has understood is not a name.
    const words = list.reduce((n, x) => n + x.split(' ').length, 0);
    if (words <= (show ? 6 : 4)) return { do: 'place', places: list, sure: show || w('кратер\\p{L}*|crater').test(t) || masked.names.length > 0 };
  }
  return null;
}
function filterOf(t: string): MissionFilter {
  const operators = OPERATORS.filter(([re]) => re.test(t)).flatMap(([, x]) => x);
  const year = /(?<!\d)((?:19|20)\d\d)(?!\d)/.exec(t);
  return {
    operators: operators.length ? operators : null,
    crewed: w('пилотируем\\p{L}+|люд\\p{L}+|человек\\p{L}*|астронавт\\p{L}*|космонавт\\p{L}*|crewed|manned|people|humans?|astronauts?|адам\\p{L}*|астронавт\\p{L}*').test(t),
    rovers: w('луноход\\p{L}*|ровер\\p{L}*|rovers?|айкезер\\p{L}*').test(t),
    year: year ? Number(year[1]) : null,
    end: w('перв\\p{L}+|first|алғашқы|бірінші').test(t) ? 'first' : w('последн\\p{L}+|недавн\\p{L}+|last|latest|recent|соңғы').test(t) ? 'last' : null,
  };
}
/** Two ends of a distance; craft are names there as well. */
function pair(said: string, names: string[], here: boolean): Name[] {
  const parts = low(said).split(/\s+(?:до|и|to|and|мен|бен|пен|—|–|-)\s+/iu);
  const craft = parts.map((p) => (missionIn(p) ? (missionOf(p) ?? null) : null));
  if (craft.some(Boolean) && parts.length === 2) {
    return parts.map((p, i) => craft[i] ?? namesIn(mask(p))[0] ?? null);
  }
  return names.length > 1 ? names.slice(0, 2) : names.length === 1 || here ? [null, ...names].slice(0, 2) : [];
}
const missionOf = (p: string) => {
  const m = missionIn(p);
  return m && `${m.stem}${m.number === null ? '' : `-${m.number}`}`;
};
export const coordinates = ([lon, lat]: LngLat) => `${lat}, ${lon}`;

// ------------------------------------------------------------ to another world --

export interface Trip {
  /** `null` is the Earth. */
  to: string | null;
  /** What is asked for there. */
  then: string;
  /** Only if there is such a place in that world: the name to look for. */
  if?: string;
}
const GO = '(?:(?:а |ну |давай |теперь |now |please |пожалуйста )*(?:вернись|вернемся|вернуться|верни(?: меня)?|возврат|назад|обратно|перейди|перейти|перел\\p{L}+|лети(?:м|те)?|полетели|полетим|слетай|покажи(?:те)?|открой|хочу|давай|отправ\\p{L}+|go|go back|back|return|fly|take me(?: back)?|show(?: me)?|open|switch)\\s+)';
const EARTH_RU = '(?:(?:назад|обратно)\\s+)?(?:на |к |ко |в )?(?:карт[уеы] |планет[уе] )?земл[юеия]';
const TO_EARTH = new RegExp(`^(?:${GO}?${EARTH_RU}(?:\\s+(?:назад|обратно))?|${GO}?(?:back )?(?:to )?(?:the )?(?:map of (?:the )?)?earth|жерге (?:қайт|ұш|орал|бар|апар)\\p{L}*|жер(?:ді|дің картасын)? (?:көрсет|аш)\\p{L}*|жер картасы\\p{L}*)[.! ]*$`, 'iu');
const TO_MOON = new RegExp(`^(?:${GO}(?:на |к |в )?(?:карт[уеы] |планет[уе] )?лун[уеаы](?:\\s+(?:назад|обратно))?|(?:карта )?лун[аыу]|на луну|${GO}(?:to )?(?:the )?(?:map of (?:the )?)?moon|(?:the )?moon|айға (?:ұш|бар|апар|қайт|орал)\\p{L}*|ай(?:ды|дың картасын) (?:көрсет|аш)\\p{L}*|ай картасы\\p{L}*)[.! ]*$`, 'iu');
const ON_MOON = /(?:^|\s)(?:на луне|on the moon|айда(?:ғы)?)(?=[\s,.:!?]|$)/iu;
const ON_EARTH = /(?:^|\s)(?:на земле|on (?:the )?earth|жер бетінде(?:гі)?|жер шарында(?:ғы)?)(?=[\s,.:!?]|$)/iu;
const without = (text: string, re: RegExp) => text.replace(re, ' ').replace(/\s+/g, ' ').replace(/^[\s,.:]+|[\s,]+$/g, '');

/** Does the request lead to another world? `here`: where the map is; `moon`: is its map installed. Questions stay where they are asked. */
export function readTrip(said: string, here: string | null, moon: boolean): Trip | null {
  const text = said.trim();
  if (here) {
    if (TO_EARTH.test(low(text))) return { to: null, then: '' };
    return ON_EARTH.test(text) ? { to: null, then: without(text, ON_EARTH) } : null;
  }
  if (!moon) return null;
  const t = low(text);
  if (TO_MOON.test(t)) return { to: 'moon', then: '' };
  if (ASK.test(t)) return null;
  const order = SHOW.test(t) || ON.test(t);
  // "Первый человек на Луне" is a question to the encyclopedia.
  if (ON_MOON.test(text) && (order || wishes(t).length > 0 || w('посадк\\p{L}+|кратер\\p{L}*|landings?|craters?|кратер\\p{L}*').test(t))) return { to: 'moon', then: without(text, ON_MOON) };
  if (!order) return null;
  const craft = missionIn(text);
  if (craft && isLunarCraft(craft) && (craft.number !== null || craft.stem !== 'apollo')) return { to: 'moon', then: text };
  const sea = lunarSea(text);
  if (sea) return { to: 'moon', then: text, if: sea };
  if (!w('кратер\\p{L}*|crater').test(t)) return null;
  const name = namesIn(mask(t))[0];
  return name ? { to: 'moon', then: text, if: name } : null;
}
