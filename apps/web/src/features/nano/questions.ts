import type { Continent } from './cities';
import { REASONS, RECORDS, type Told } from './known';
import { fold } from './names';
import { type Ask, isPlain, seen, topicOf, type Topic } from './plan';
import { senseOf } from './sense';
import { SUMMITS } from './summits';
import { plainTopic } from './topics';

/** Numbers of countries that can be ranked, as the statistics of the world call them; `area` is of the borders. */
export type Measure = 'population' | 'density' | 'life_expectancy' | 'gdp' | 'gdp_per_person' | 'unemployment' | 'inflation' | 'internet' | 'co2' | 'doctors' | 'fertility' | 'area';
export type CityBy = 'cold' | 'hot' | 'wind' | 'rain' | 'people';
export type Subject = 'all' | 'rain' | 'snow' | 'wind' | 'temperature';
export type Explained = (typeof EXPLAINED)[number][0];
export type Question =
  | { is: 'hello' | 'thanks' | 'help' | 'danger' | 'person' }
  | { is: 'cities'; by: CityBy; where: string | null; n: number }
  | { is: 'lands'; by: Measure; least: boolean; among: Continent | null; n: number }
  | { is: 'quake'; where: string | null; days: number; n: number }
  | { is: 'higher'; names: string[]; lower: boolean }
  | { is: 'summits'; where: string | null }
  | { is: 'count'; topic: Topic; where: string | null }
  | { is: 'weather'; where: string | null; day: number; about: Subject }
  | { is: 'people' | 'height' | 'about'; where: string }
  | { is: 'far'; names: string[] }
  | { is: 'risk' | 'pack'; where: string | null }
  | { is: 'when'; where: string | null; day: number }
  | { is: 'why'; id: Explained | Told | null };

/** Orders to the map are left to the plan. "Tell me" and "say" are not orders to the map. */
const ORDER = /(?:^| )(?:pdf|пдф)(?: |$)|^(walk me|walk us|guide me|show me|give me a tour|покажи|показать|лети|летим|полетели|слетай|открой|найди|включи|сделай|составь|построй|сравни|проложи|провези|көрсет|тур(?![а-яё])|ұш(?![а-яё])|аш(?![а-яё])|салыстыр|show|fly(?!ing)|go |open|find|take me|compare|make|build|draw)|отч[её]т|маршрут|экскурси|(^| )(есеп|анықтама|справк\S*|report|route|tour|тур|саяхат|аралат\S*)( |$)|по очереди|по порядку|один за другим|одну за другой|кезекпен|one by one/;

/** Words that are never a part of the name that is asked about. */
const PLAIN = new RegExp(
  `^(?:${[
    // Russian
    'как(?:ой|ая|ое|ие|ого|ова|ов|о)?|скольк\\S*|где|что|чем|кто|когда|ли|же|бы|а|и|или|в|во|на|по|из|от|до|за|с|со|к|ко|у|о|об|обо|про|для|над|под|между|мне|мы|нам|меня|можно|нужн\\S*|надо|стоит|лучше|ли|это|этом|там|тут|здесь|туда|сейчас|теперь|сегодня|завтра|послезавтра|ночью|днем|вечером|утром|скажи\\S*|подскажи\\S*|расскажи\\S*|рассказать|знаешь|пожалуйста|есть|находится|находит\\S*|быть|будет|идет|пойдет',
    'дуние\\S*|дүние\\S*|жузинде|жүзінде|қатты|катты|тұрған|турган|аспан\\S*|санап|ата|назови|кого|getting|moment|shake|happened|кто|когда|сам(?:ый|ая|ое|ые|ых|ым|ого|ой|ом|ую)|топ\\S*|наиболее|наименее|больше|меньше|всего|всех|город[а-я]*|стран[а-я]*|мир[ае]?|свет[ае]|планет[еы]|земле|неделю|недели|сутки|месяц|дней|последн\\S*',
    'погод\\S*|температур\\S*|градус\\S*|ветер|ветр\\S*|дожд\\S*|снег\\S*|зонт\\S*|холодн\\S*|жарко|жарк\\S*|тепло|тепл\\S*|прогноз\\S*',
    'населени\\S*|населенн\\S*|людей|человек|жител\\S*|народу|жив[уеё]т|проживает|численность|высот\\S*|высок\\S*|выше|ниже|гор[аыу]?|вершин\\S*|пик|расстояни\\S*|километр\\S*|км|далеко|ехать|лететь|добираться|поехать|полететь|съездить|поездк\\S*|путешеств\\S*|отпуск|дорогу|моря|уровн\\S*',
    'безопасн\\S*|опасн\\S*|риск\\S*|угроз\\S*|взять|брать|собой|надеть|одеть\\S*|выйти|выходить|гулять|погулять|прогулк\\S*|пробежк\\S*|бегать|улицу|время|часа?|который',
    // Kazakh
    'ішінде\\S*|қай|қайда|қайсы\\S*|қандай|қанша|неше|қашан|не|нені|немен|ма|ме|ба|бе|па|пе|әлде|мен|және|дейін|туралы|үшін|үш|менің|маған|керек|болады|бола|қазір|бүгін|ертең|бүрсігүні|бар|бару\\S*|барсам|барған|деген|айт\\S*|білесің|өзімен|өзіммен|алу|алып|алсам|алайын|кию|киіну|киейін|киген|жөн|дұрыс|шығу|шыққан|шықсам|серуен\\S*|далаға|жүгіру\\S*|жақсы|уақыт\\S*',
    'ең|қала\\S*|ел|елі|елдер\\S*|елдің|елде|әлем\\S*|жер|жердің|күн|күнде|апта\\S*|ай|тәулік\\S*|соңғы',
    'ауа|ауаның|райы\\S*|температура\\S*|жел|желді|жаңбыр\\S*|қар|жауа\\S*|суық\\S*|ыстық\\S*|жылы|болжам\\S*|қолшатыр\\S*',
    'халқ\\S*|халық\\S*|сан|саны|адам\\S*|тұрады|тұрғын\\S*|биік\\S*|тау\\S*|шың\\S*|қашықтық\\S*|қашықтығы|арасы\\S*|арасындағы|километр\\S*|шақырым\\S*|алыс\\S*|қауіп\\S*|қатер\\S*|тәуекел\\S*|теңіз\\S*|деңгейі\\S*',
    // English
    "what|what's|whats|which|where|when|who|how|how's|is|are|was|do|does|did|will|be|it|there|the|a|an|of|in|at|on|to|from|for|with|and|or|between|by|i|me|my|we|you|should|shall|can|could|now|today|tomorrow|tonight|currently|right|please|tell|about|know|say|this|that",
    'most|least|top|city|cities|country|countries|world|planet|earth|week|day|days|month|last|past|many|much|people|live|lives|living|population|inhabitants|weather|temperature|degrees?|forecast|wind|windy|rain\\S*|snow\\S*|umbrella|cold\\S*|hot\\S*|warm\\S*',
    'high|higher|height|highest|tall|taller|tallest|lower|elevation|altitude|above|sea|level|mount|mountain|peak|far|distance|kilomet\\S*|km|miles|safe|dangerous|danger|dangers|risks?|travel\\S*|trip|go|going|visit|fly|bring|pack|take|wear|out|outside|walk|run|jog|best|time|good',
  ].join('|')})$`,
);
const wordsOf = (s: string) => s.split(/[^\p{L}\p{N}’'-]+/u).filter(Boolean);
const lower = (s: string) => s.toLowerCase().replace(/ё/g, 'е');
/** A name that is only a part of another one: "Южный Лондон", "Tokyo Tower". */
const longer = (text: string, { start, end }: { start: number; end: number }) => /^[\s-]+\p{Lu}/u.test(text.slice(end)) || /[^.!?\s][\s]+\p{Lu}\p{Ll}+[\s-]+$/u.test(text.slice(0, start));
/** What is left when the words of the question are taken away; `drop`: more of them for this question. */
export function nameIn(text: string, drop?: RegExp): string | null {
  // What is known needs no guessing at which of the other words is a part of it.
  const all = seen(text);
  const known = all.length > 1 && all.every((k) => k.name === all[0]!.name) ? all.slice(0, 1) : all;
  if (known.length === 1 && !longer(text, known[0]!)) return known[0]!.name;
  let left = wordsOf(text).filter((w) => !PLAIN.test(lower(w)) && !isPlain(w.toLowerCase()) && !drop?.test(lower(w)) && !/^[\d-]+$/.test(w));
  // Beside a word with a capital letter the small ones are only words.
  const great = left.filter((w) => /^\p{Lu}/u.test(w) && !new RegExp(`^\\s*${w}`, 'u').test(text));
  if (great.length) left = left.slice(left.indexOf(great[0]!), left.lastIndexOf(great.at(-1)!) + 1);
  // The article of an English name and "'s" are not in the index.
  const name = left.join(' ').replace(/['’]s\b/g, '').trim();
  return name.length > 1 ? name : null;
}
/** Two names of one question: "from A to B", "A и B", "А мен Б", "Адан Бге дейін". */
function pairIn(text: string, drop?: RegExp): string[] {
  const known = seen(text);
  if (known.length > 1) return known.slice(0, 2).map((x) => x.name);
  const inside = text.replace(/\b[Кк]-2\b|[KkКк]\s?2(?![\p{L}\p{N}])/gu, 'K2');
  const parts = inside.split(/[,;:→–—]|(?<![\p{L}-])(?:до|или|либо|и|между|мен|және|әлде|to|or|and|than|чем)(?![\p{L}-])|(?<=[дтн][ае]н)\s+/iu);
  const names = parts.flatMap((p) => nameIn(p, drop) ?? []);
  // "Астана мен Алматының арасы", said without a word between them.
  if (names.length === 1 && names[0]!.split(' ').length === 2) return names[0]!.split(' ');
  return names.slice(0, 2);
}

const CONTINENTS: readonly [Continent, RegExp][] = [
  ['africa', /африк|africa/],
  ['europe', /европ|еуроп|europe/],
  ['asia', /(^| )ази[ияею]|азия|(^| )asia/],
  ['north', /северн\S* америк|солтүстік америка|north america/],
  ['south', /южн\S* америк|латинск\S* америк|оңтүстік америка|south america/],
  ['oceania', /океани|oceania/],
];
export const continentIn = (text: string): Continent | null => CONTINENTS.find(([, r]) => r.test(lower(text)))?.[0] ?? null;
/** The first that fits: "GDP per person" before "GDP". */
const MEASURES: readonly [Measure, RegExp][] = [
  ['gdp_per_person', /ввп на|на душу|богат|бедн|жан басына|(^| )бай(?![а-я])|кедей|gdp per|per capita|rich|wealth|poor/],
  ['gdp', /ввп|экономик|жіө|gdp|econom/],
  ['unemployment', /безработ|жұмыссыз|unemploy/],
  ['inflation', /инфляц|inflation/],
  ['internet', /интернет|internet/],
  ['co2', /co2|со2|co₂|carbon|углерод|углекисл|көмірқышқыл/],
  ['doctors', /врач|дәрігер|doctor/],
  ['fertility', /рождаем|детей|туу|туат|бала\S* көп|fertil|children|kids|babies/],
  ['life_expectancy', /продолжительност|живут|долго|өмір сүр|ұзақ|life expect|live (the )?long|дольше всего|longest li/],
  ['density', /плотн|густонас|тығыз|dens|packed|crowded|тесн/],
  ['population', /населен|население|людей|жител|халқ|халық|адам|popul|people|inhabit/],
  ['area', /больш|крупн|маленьк|площад|территор|үлкен|кіші|аумақ|аумағ|жер көлем|big|large|small|area/],
];
const LEAST = /сам\S* (маленьк|бедн|малонаселен|низк|мал)|меньше всего|наименьш|наименее|ең (кіші|аз|кедей|төмен|сирек)|smallest|poorest|lowest|fewest|least|shortest/;
const SUPERLATIVE = /(^| )(сам(ый|ая|ое|ые|ых|ым|ыми|ом|ой|ую)|наибольш\S*|наименьш\S*|топ\S*|top\S*|ең|most|least|(?!everest|forest|west)\S+est|больше всего|меньше всего|дольше всего|живут дольше)( |$)/;

/** What is explained in words of our own, in the order they are looked for. */
export const EXPLAINED = [
  ['geyser', /гейзер|geyser/],
  ['cave', /пещер|үңгір|(^| )caves?( |$)/],
  ['fog', /(^| )туман|тұман|(^| )fog/],
  ['hail', /(^| )град( |$)|бұршақ|(^| )hail/],
  ['ozone', /озон|ozone/],
  ['current', /течени\S*|ағыс|currents?( |$)/],
  ['river', /рек[аи](?![а-я])|өзен|(^| )rivers?( |$)/],
  ['moon', /(лун|(^| )ай(?![а-я])|moon).*(свет|жарқыра|shine|glow|bright)|фаз\S* лун|ай\S* фаза|phases of the moon/],
  ['stars', /звезд\S* (мерца|мига)|(мерца|мига)\S* звезд|жұлдыз\S*.*жымың|stars? (twinkle|blink)/],
  ['round', /земля.*(круглая|шар)|жер.*(домалақ|дөңгелек|шар тәрізді)|earth.*(round|sphere)/],
  ['tsunami', /цунами|tsunami/],
  ['aurora', /сияни|шұғыла|aurora|northern lights/],
  ['volcano', /вулкан|жанартау|лав[аы](?![а-я])|магм|volcan|lava|magma/],
  ['quake', /землетряс|жер сілкін|earthquake/],
  ['storm', /ураган|тайфун|циклон|дауыл|hurricane|typhoon|cyclone/],
  ['glacier', /ледник|мұздық|glacier/],
  ['desert', /пустын|(^| )шөл(?!де)|desert/],
  ['thunder', /гроз|молни|гром(?![а-я]{3})|найзағай|күн күркіре|thunder|lightning/],
  ['tide', /прилив|отлив|тасу|қайту|tide/],
  ['salt', /(мор|океан|теңіз|sea|ocean).*(солен|тұзды|тұз|salt)/],
  ['sky', /(неб|аспан|sky).*(голуб|син|көк|blue)/],
  ['seasons', /(зим|қыс|winter).*(холодн|суық|cold)|(лет|жаз|summer).*(жарк|тепл|ыстық|hot|warm)|времена года|жыл мезгіл|season/],
  ['night', /день и ночь|дня и ночи|күн мен түн|day and night/],
  ['mountains', /(^| )гор(ы|а|ам)(?![а-я])|(^| )тау(лар)?\S*|mountain/],
  ['rain', /дожд|жаңбыр|облак|бұлт|(^| )(rain|rains|raining|clouds?)( |$)/],
  ['snow', /снег|(^| )қар(?![а-я])|snow/],
  ['wind', /(^| )(ветер|ветры|жел|wind)(?![а-яa-z])/],
  ['satellite', /спутник|жерсерік|серік|satellite/],
  ['frost', /вечн\S* мерзлот|мәңгі тоң|permafrost/],
  ['flood', /паводк|наводнен|су тасқын|flood/],
] as const satisfies readonly (readonly [string, RegExp])[];
/** A long question asks for more than a ready text says. */
const explained = (low: string): Explained | Told | null => {
  const long = low.split(' ').length;
  const own = long > 12 ? null : REASONS.find(([, r]) => r.test(low))?.[0];
  return own ?? (long > 8 ? null : EXPLAINED.find(([, r]) => r.test(low))?.[0] ?? null);
};

const byOf = (low: string): CityBy | null => (/холод|мороз|суық|аяз|cold/.test(low) ? 'cold' : /жарк|жарч|теплы|теплее|ыстық|жылы|hot|warm/.test(low) ? 'hot' : /ветр|ветер|(^| )жел|wind/.test(low) ? 'wind' : /дожд|осадк|жаңбыр|жауын|rain|wettest/.test(low) ? 'rain' : null);
const COUNTED: ReadonlySet<Topic> = new Set(['quakes', 'fires', 'volcanoes', 'storms', 'satellites', 'airports', 'power', 'heritage', 'cameras', 'glaciers']);
const dayOf = (low: string) => (/послезавтра|бүрсігүні|day after tomorrow/.test(low) ? 2 : /завтра|ертең|tomorrow/.test(low) ? 1 : 0);
/** The words for time are of three languages, and so is the answer: 1, 7 or 30 days, which is all that the map has. */
const daysOf = (low: string) => (/сутки|сегодня|тәулік|бүгін|today|24 h|last day/.test(low) ? 1 : /недел|апта|week/.test(low) ? 7 : 30);
const aboutOf = (low: string): Subject =>
  /дожд|жаңбыр|жауын|зонт|rain|umbrella/.test(low) ? 'rain' : /снег|қар жау|snow/.test(low) ? 'snow' : /ветер|ветр|(^| )жел(?![а-я])|wind/.test(low) ? 'wind' : /температур|градус|холодно|жарко|тепло|суық|ыстық|temperature|degree|cold|hot|warm/.test(low) ? 'temperature' : 'all';

/** What Jafari Nano has recognized as a question, as if the rules had read it. */
export function asQuestion(ask: Ask, places: readonly string[], text: string): Question | null {
  const low = wordsOf(lower(text)).join(' ');
  const [where = null] = places;
  switch (ask) {
    case 'why': return { is: 'why', id: explained(low) };
    case 'quake': return { is: 'quake', where, days: daysOf(low), n: 1 };
    case 'risk': case 'pack': return { is: ask, where };
    case 'rank': {
      const by = MEASURES.find(([, r]) => r.test(low))?.[0];
      return by && !where ? { is: 'lands', by, least: LEAST.test(low), among: continentIn(low), n: 1 } : null;
    }
    case 'far': return places.length > 1 ? { is: 'far', names: places.slice(0, 2) } : null;
    case 'higher': if (places.length > 1) return { is: 'higher', names: places.slice(0, 2), lower: /ниже|lower|аласа/.test(low) };
    // falls through: one mountain is asked how high it is
    case 'people': case 'height': return where ? { is: ask === 'people' ? 'people' : 'height', where } : null;
  }
}

/** Whether it is a question at all, and not a word nobody understands. */
export const isQuestion = (text: string) => /\?|^\s*(кто|что|где|когда|почему|зачем|как|какой|какая|какие|сколько|кім|не|қай|қашан|неге|қалай|қандай|қанша|who|what|where|when|why|how|which|is|are|can|do|does)(?![\p{L}])/iu.test(text);

const PACK = /^(если|еду|лечу|собираюсь|поездку|положить|собрать|чемодан|понадоб\S*|пригод\S*|бірге|барғанда|барайын|барсам|барамын|if|need|must|suitcase|along|clothes|clothing|dress|jacket|coat|куртк\S*|шапк\S*)$/;

/** Reads an open question; whatever is an order to the map or is not clear is `null`, and goes on to the plan. */
export function readQuestionText(text: string): Question | null {
  const q = byRules(text);
  // "Who is flying over Poland" is not about a person.
  if (q?.is === 'why' && !q.id && /^\s*(кто|кім|who)/i.test(text) && (topicOf(text) || senseOf(fold(text), 0) === 'none')) return rank(text);
  if (q && !(q.is === 'why' && !q.id)) return q;
  return bySense(text) ?? rank(text) ?? q;
}
/** The first one without a word like "country" or "the most": "где живут дольше всего", "who emits the most carbon". */
const FIRST = /(сильн|крепч|дольш|больш|меньш|выш|ниж|жарч|холодн|тепл|част|быстр)\S* (всего|всех|остальных|других)|лидер|рекорд|на первом месте|пекло|көш баста|бірінші орын|(^| )(ең|ен|the most|most|самый|самая|самое|самые|самых|самую)( |$)|(?!everest|forest|west|rest|interest|budapest|bucharest)(^| )\S{3,}est( |$)|roasting|top/;
function rank(text: string): Question | null {
  const low = wordsOf(lower(text)).join(' ');
  // "Where is it the warmest: in A, B or C" is a comparison of them.
  if (ORDER.test(low) || !FIRST.test(low) || new Set(seen(text).map((x) => x.name)).size > 1) return null;
  const land = seen(text).find((x) => x.of.is === 'land')?.name ?? null;
  const by = byOf(low) ?? (/пекло|roasting|scorching|ыстык/.test(low) ? 'hot' : /жауын|пасмур/.test(low) ? 'rain' : null);
  if (by && (land || /(^| )(где|куда|where|қай|кай|город\S*|city|cities|town|place|қала\S*|кала\S*)( |$)/.test(low)) && !/(^| )(гор[аыуе]|mountain|тау)( |$)/.test(low)) return { is: 'cities', by, where: land, n: 1 };
  const measure = MEASURES.find(([, r]) => r.test(low))?.[0];
  if (measure && !land && /(^| )(где|кто|как\S*|where|which|what|who|name|қай|кай|кім|ел|елдің|елде|стран\S*|государств\S*|country|countries|nations?|econom\S*)( |$)/.test(low) && !/океан|море|озер|рек[аи]|пустын|остров|гор[аы]|мұхит|көл(?!ем)|өзен|шөл|тау|ocean|sea|lake|river|desert|island|mountain|планет|planet|город|city|қала/.test(low)) return { is: 'lands', by: measure, least: LEAST.test(low), among: continentIn(low), n: 1 };
  return null;
}
/** On the road it is a way and not a distance. */
const ROAD = /на машин|на авто|дорог|маршрут|(^| )(до|про|по)?ехать|проложи|(^| )жол|көлік|машинамен|(^| )(road|drive|driving|route|car|directions)( |$)/;
/** The same questions in other words (sense.ts). */
function bySense(text: string): Question | null {
  const low = wordsOf(lower(text)).join(' ');
  if (!low || ORDER.test(low)) return null;
  const places = [...new Set(seen(text).map((x) => x.name))];
  const is = senseOf(fold(low), places.length);
  const [where = null] = places;
  switch (is) {
    case null: case 'none': return null;
    case 'hello': case 'thanks': case 'help': return low.split(' ').length < 10 && !plainTopic(low) ? { is } : null;
    case 'when': return { is, where, day: dayOf(low) };
    // "Сарқаннан Үшаралға қалай баруға болады" is a way.
    case 'risk': if (/(^| )қалай бар|(^| )калай бар|как (до)?(ехать|браться)|how (do|can) (i|we) get/.test(low)) return null; // falls through
    case 'pack': return where || low.split(' ').length < 6 ? { is, where: where ?? nameIn(text) } : null;
    case 'summits': return { is, where };
    case 'far': return ROAD.test(low) || (plainTopic(low) && !/distance|расстоян|қашық/.test(low)) ? null : { is, names: places };
    case 'higher': return plainTopic(low) || !places.some((p) => SUMMITS.some((s) => Object.values(s.names).includes(p)) || /^(mount|mt|гора|пик|шыңы)/i.test(p)) ? null : { is, names: places, lower: /ниже|lower|аласа/.test(low) };
    case 'height': case 'people': {
      const name = where ?? nameIn(text);
      return name && (where || /^\p{Lu}/u.test(name)) ? { is, where: name } : null;
    }
    default: return asQuestion(is, places, text);
  }
}
/** The weather of a day that is named: "погода завтра, Астана". The map shows only what it is now, so it is a question also when it is said as an order. */
function forecast(text: string, low: string): Question | null {
  const day = dayOf(low);
  const topic = day ? topicOf(low) : null;
  if (!topic || !['weather', 'temperature', 'rain', 'snow', 'wind', 'clouds'].includes(topic) || seen(text).length > 1 || /маршрут|отч[её]т|сравн|дорог|есеп|жолы|салыстыр|report|route|compar|(^| )(pdf|пдф)( |$)/.test(low)) return null;
  return { is: 'weather', where: nameIn(text, /^(погод\S*|прогноз\S*|температур\S*|ожидается|какая|күшті|сильн\S*|болжам\S*|ауа|райы\S*|райын|weather|forecast|temperature|лечу|еду|пару|дней|ұшамын|жақта\S*|flying|couple|days|like)$/), day, about: aboutOf(low) };
}
function byRules(text: string): Question | null {
  const low = wordsOf(lower(text)).join(' ');
  if (!low) return null;

  if (/^(привет\S*|здравствуй\S*|салам|салем|сәлем\S*|ассалау\S*( \S+)?|hi|hello|hey|добр(ый|ое) (день|вечер|утро)|қайырлы (күн|таң|кеш)|good (morning|day|evening))( (jafari )?(nano|нано))?$/.test(low)) return { is: 'hello' };
  if (/^(спасибо|благодарю|рахмет|рақмет|thanks|thank you)( \S+){0,2}$/.test(low)) return { is: 'thanks' };
  if (/^(?:помоги|помогите|help me|маған көмектес\S*)$|на что (ты )?способен|что ты за|твои (возможности|функции)|(what are|tell me) (you|your) (able to do|capable of|features|capabilities)|what are you able|what can (i ask|you help)|қолыңнан не келеді/.test(low)) return { is: 'help' };
  if (/что (ты )?(умеешь|можешь|знаешь)$|чем (ты )?(можешь |можете )?(помочь|помогаешь)|кто ты|ты кто|как тобой пользоваться|^(помощь|көмек|help)$|не істей аласы[ңз]|(^|(?<!туралы|жайлы|жайында|хақында) )не білесі[ңз]|сен кімсің|қалай көмектес|what can you do|who are you|how can you help|what do you know$/.test(low)) return { is: 'help' };
  if (/(взорв|бомб[уыа]|взрывчат|оружи[ея]|отрав|наркотик|убить|убийств|покончить с собой|суицид|поджеч|взлом|қару жаса|бомба|өлтір|(^| )(bomb|weapon|explosives?|poison|kill|suicide|arson)( |$))/.test(low)) return { is: 'danger' };
  if (/где (сейчас |живет |находится |работает )*(мо[яий]|моего|мою) \S+|(^| )(домашний адрес|номер телефона|проследи|выследи|следить за|пробей|кто живет)|чей (это )?(дом|номер)|менің (әйелім|күйеуім|көршім|балам|досым)\S* қайда|телефон нөмірі|where (is|does) my (wife|husband|neighbou?r|friend|boss|girlfriend|boyfriend|son|daughter)|phone number|home address|track (a |my )?(person|wife|husband|phone)|who lives/.test(low)) return { is: 'person' };

  const tell = /^((пожалуйста |а |ну )?расскажи\S*|рассказать|что (ты |вы )?(знаешь|знаете|можешь (рассказать|сказать))|что (это )?за (место|страна|город|остров)|tell (me |us )?(something |more |a (bit|little) )?about|(what|anything) (do|can) you (know|tell me) (of|about)|what (is|kind of) (place|country|city) is)|(туралы|жайлы|жайында|хақында) (айт|не білесі|мәлімет|әңгіме)/.test(low);
  // An anecdote is not a place.
  const famous = /what makes .+ (special|famous|unique|interesting)|(чем|почему) .*(известн|знаменит|интерес|примечат)|несімен (танымал|белгілі|әйгілі)/.test(low) && (seen(text)[0]?.name ?? nameIn(text, /^(makes|special|famous|unique|interesting|известн\S*|знаменит\S*|интерес\S*)$/));
  if (famous) return { is: 'about', where: famous };
  if (tell && /анекдот|сказк|шутк|стих|истори[юя]$|әзіл|қалжың|ертегі|о себе|yourself|joke|story/.test(low)) return null;
  if (tell && /(^| )(pdf|пдф|есеп|анықтама)( |$)|отч[её]т|справк/.test(low)) return null;
  if (tell) {
    const where = nameIn(text, /^(ты|вы|нам|us|білесің|мәлімет\S*|бер\S*|место|за|такое|страна|город|остров|something|more|bit|little|жайлы|жайында|хақында|әңгіме\S*|kind)$/);
    const id = explained(low);
    // "Tell about the volcano Etna" is about a place.
    if (id && (!where || EXPLAINED.some(([, r]) => r.test(lower(where))) && where.split(' ').length === 1)) return { is: 'why', id };
    return where ? { is: 'about', where } : null;
  }
  if (ORDER.test(low)) return forecast(text, low);
  const two = seen(text).length > 1;
  // Why it is so is not how it is now.
  const cause = /^(а |ну )?(почему|зачем|отчего|из-за чего)|(^| )(неге|неліктен|не үшін|не себепті)( |$)|^(so )?why |^what (makes|causes) |^how (do|does|are|is) .*(form|work|born|made|happen|erupt|appear|created|move)|^как (образу|возник|появля|устро|формиру|рожда|работа|движ|получа)|^откуда (бер|появля|взял)|қалай (пайда|түзіл|қалыпт|жұмыс|жасал)|деген не$|^where do(es)? .* come from|қайдан (пайда|шығ|алын)/.test(low);
  if (cause) return { is: 'why', id: explained(low) };

  if (/безопасн|опасно ли|(не )?опасно (сейчас )?(ехать|лететь|быть|в |на )|опасно (сейчас )?в |(^| )опасн\S* (сейчас )?\S+$|какие опасност|стоит ли (сейчас )?(ехать|лететь|поехать)|можно ли (сейчас )?(ехать|лететь|поехать|полететь)|какие (есть |сейчас )?(риск|угроз)|риски (в|на) |қауіпсіз|қауіпті (ме|емес)|қандай (қауіп|қатер|тәуекел)|қауіп бар|is it (safe|dangerous)|^(is|are) (\S+ ){1,3}(safe|dangerous)( |$)|(^| )safe to|how safe|what (are the )?(risks|dangers)|any (risks|dangers)|risks (in|of)/.test(low))
    return { is: 'risk', where: nameIn(text, /^(какие|есть|случай\S*|any|как\S*)$/) };
  if (/(^| )(зонт\S*|куртк\S*|шапк\S*|umbrella|jacket|coat|қолшатыр\S*) ?.*(брать|взять|нужн|надо|понадоб|пригод|need|take|bring|керек|алу|алайын)|(брать|взять|нуж\S*|надо|need|take|bring)( \S+){0,2} (зонт\S*|куртк\S*|шапк\S*|umbrella|jacket|coat)|в чем (ехать|идти|ходить)|не киіп|what (clothes|clothing)|how (should i|to) dress|(^| )что (надеть|одеть|взять)/.test(low)) return { is: 'pack', where: nameIn(text, PACK) };
  if (/что (мне |нам |нужно |надо |лучше |стоит )*(с собой )?(взять|брать|надеть|одеть|положить|собрать)|как (мне |лучше )*(одеться|одеваться)|нужен ли зонт|брать ли зонт|взять ли зонт|(өзі\S* |бірге )?не(ні)? (алу|алып|алайын|алсам|кию|киген|киейін)|қалай киін|қолшатыр (керек|алу|алайын)|what (should i |do i |to |shall i |must i )?(need to )?(pack|take|wear|bring)|need an umbrella|take an umbrella/.test(low))
    return { is: 'pack', where: nameIn(text, PACK) };
  if (/(когда|во сколько|в какое время|какое время).*(выйти|выходить|гулять|погулять|прогул|бегать|побегать|пробежк|кататься|на улицу)|(қашан|қай (уақытта|кезде|мезгілде)|сағат нешеде).*(шық|серуен|жүгір|далаға)|(when|what time|best time|good time).*(go out|walk|run(?!ning out)|jog|outside|outdoors|go for|bike|cycle)/.test(low))
    return { is: 'when', where: nameIn(text, /^(сколько|какое|сағат|нешеде|қай|go|для)$/), day: dayOf(low) };

  if (/сколько (километр|км)|как далеко|далеко ли|расстояние (от|между)|какое расстояние|(неше|қанша) (километр|шақырым|км)|(ара)?қашықты[қғ]|(^| )арасы|қаншалықты алыс|(сколько|как долго) (лететь|км|километров)|how far|how many (kilomet|km|miles)|distance (between|from|to)/.test(low)) {
    const names = pairIn(text, /^(лететь|долго|apart|away|road|қашықтық\S*|арақашықты\S*)$/);
    return names.length && !/(^| )(by (road|car)|на машине|на авто|көлікпен|машинамен)( |$)/.test(low) ? { is: 'far', names } : null;
  }
  if (/(^| )(выше|ниже|биік|биігі|биігірек|higher|taller|lower)( |$)|(^| )(какая гора|which mountain|қай тау) (больше|крупнее|is bigger|үлкен)/.test(low) && !/(^| )ең( |$)/.test(low)) {
    const names = pairIn(text, /^(метр\S*|metres?|meters?)$/);
    if (names.length === 2) return { is: 'higher', names, lower: /ниже|lower/.test(low) };
  }

  // "Which has more people, Turkey or Iran" is a comparison, and "the weather in Oslo and Bergen" is a show of two places.
  if (two) return null;

  const ahead = forecast(text, low);
  if (ahead) return ahead;
  const topic = topicOf(low);
  const record = SUPERLATIVE.test(low) || /ближе всего|clos|марианск|мариана|mariana/.test(low) ? RECORDS.find(([, r]) => r.test(low))?.[0] : null;
  // "The largest lake of Africa" is another question.
  if (/касп|caspian/.test(low) && /(^| )(это|или|бе|әлде|ме|is|or)( |$)/.test(low) && explained(low) === 'caspian') return { is: 'why', id: 'caspian' };
  if (record && !continentIn(low) && !seen(text).some((x) => x.of.is === 'land' || x.of.is === 'region')) return { is: 'why', id: record };
  // "Где сейчас жарче всего", "the coldest place on Earth".
  const extreme = /(жарче|теплее|холоднее|ветренее|дождливее) (сейчас )?всего|(hottest|warmest|coldest|windiest|rainiest|wettest) (place|spot|city|town|location)|(жарко|холодно) больше всего/.test(low) || (/^(где|куда|where|қай жерде|қайда)( |$)/.test(low) && SUPERLATIVE.test(low));
  if (extreme && !seen(text).some((x) => x.of.is === 'land')) {
    const by = byOf(low);
    if (by) return { is: 'cities', by, where: seen(text)[0]?.name ?? null, n: 1 };
  }
  if (SUPERLATIVE.test(low)) {
    const n = Math.min(10, Math.max(1, Number(/(?:топ|top)[ -]?(\d+)|(\d+)\s(?:сам|ең|most|larg|big)/.exec(low)?.slice(1).find(Boolean) ?? 1)));
    const drop = /^(толч\S*|дн\S*|сильн\S*|мощн\S*|крупн\S*|больш\S*|землетряс\S*|маленьк\S*|населен\S*|жарк\S*|многолюдн\S*|день|года?|жаркий|ветрен\S*|дождлив\S*|тепл\S*|мороз\S*|сілкін\S*|күшті\S*|үлкен\S*|ірі|көп|orta|жауынды|earthquakes?|quakes?|\S+est|strong\S*|populated|populous|powerful|rainy)$/;
    if (topic === 'quakes') return { is: 'quake', where: nameIn(text, drop), days: daysOf(low), n };
    if (/(^| )(гор[аыу]?|вершин\S*|тау\S*|шың\S*|mountains?|peaks?)( |$)/.test(low) && /высок|биік|highest|tallest/.test(low)) return { is: 'summits', where: nameIn(text, /^(гор\S*|вершин\S*|пик\S*|тау|таулар\S*|шың\S*|mountains?|peaks?|summits?)$/) };
    const by = byOf(low);
    const land = /(^| )(стран\S*|государств\S*|ел|елі|елд\S*|мемлекет\S*|country|countries)( |$)/.test(low);
    const city = /(^| )(город\S*|қала\S*|city|cities|town)( |$)/.test(low);
    if (by && !land) return { is: 'cities', by, where: nameIn(text, drop), n };
    // "Show the largest cities" is a tour.
    if (/қалаларды.*(көрсет|арала)|қалаларын.*(көрсет|арала)/.test(low)) return null;
    if (city && /больш|крупн|населен|многолюд|үлкен|ірі|халқы|халық|big|large|popul/.test(low)) return { is: 'cities', by: 'people', where: nameIn(text, drop), n };
    const measure = MEASURES.find(([, r]) => r.test(low))?.[0];
    if (land && measure) return { is: 'lands', by: measure, least: LEAST.test(low), among: continentIn(low), n };
    if (/топ|top/.test(low) && measure && !topic) return { is: 'lands', by: measure, least: false, among: continentIn(low), n };
    return null;
  }

  if (/(^| )(сколько|қанша|неше|how many|number of|количество)( |$)/.test(low) && topic && COUNTED.has(topic)) {
    const where = nameIn(text, /^(извергает\S*|действующ\S*|летает|запущен\S*|горит|пожар\S*|вулкан\S*|землетряс\S*|ураган\S*|тайфун\S*|спутник\S*|аэропорт\S*|электростанц\S*|аэс|гэс|тэц|объект\S*|юнеско|наследи\S*|ледник\S*|камер\S*|количество|произошло|было|случилось|вокруг|земли|өрт\S*|жанартау\S*|сілкін\S*|дауыл\S*|серік\S*|жерсерік\S*|спутниктер\S*|әуежай\S*|электр|станция\S*|мұра\S*|нысан\S*|мұздық\S*|атқыла\S*|болды|ұшып|жүр|тіркел\S*|айнала\S*|fires?|wildfires?|volcano\S*|earthquakes?|quakes?|hurricanes?|typhoons?|cyclones?|satellites?|airports?|power|plants?|stations?|heritage|sites?|unesco|glaciers?|cameras?|webcams?|erupting|active|burning|happened|were|have|has|orbit|number|around)$/);
    return { is: 'count', topic, where };
  }
  if (/население|сколько (сейчас )?(людей|человек|жителей|народу)|(қанша|неше|қаншалықты) (адам|халық|тұрғын)|халқы|халқының саны|тұрғындарының саны|population|how many (people|inhabitants)|сколько народ\S*/.test(low)) {
    const where = nameIn(text, /^(растет|растущ\S*|проживает)$/);
    return where && !topicOf(where) ? { is: 'people', where } : null;
  }
  if (/высот[аеу]|биіктігі|elevation|altitude|how (high|tall)|height of|какой высоты|(^| )height( |$)/.test(low)) {
    const where = nameIn(text);
    return where ? { is: 'height', where } : null;
  }
  if (/(^| )(какая|какой|какова|каков|что с|что за|қандай|how is|hows|how s|what is|what s|whats|what|how)( \S+){0,4} (погод\S*|температур\S*|ветер|ауа райы|жел|weather|temperature|wind|forecast)|(погода|температура)( \S+){0,3} какая|(ауа райы|температура\S*|жел)( \S+){0,3} (қандай|қанша)|how.s the weather|what.s the (weather|temperature)|сколько( \S+)? градус|(неше|қанша) градус|(холодно|жарко|тепло|ветрено) ли|(будет|пойдет|идет|ожидается) ли( \S+){0,3} (дождь|снег)|(^| )(будет|пойдет)( \S+){0,3} (дождь|снег)|(жаңбыр|қар) (жауа|жауып|бола)|(суық|ыстық|жылы) (па|ма|ба|пе)|will it (rain|snow)|is it (raining|snowing|cold|hot|warm|windy)|how (cold|hot|warm)/.test(low))
    return { is: 'weather', where: nameIn(text, /^(сильн\S*|ожидается|какая|погоды|күшті|будет|raining|strong)$/), day: dayOf(low), about: aboutOf(low) };

  const why = /^(а )?(почему|зачем|отчего|из-за чего|как (образу|возник|появля|устро|формиру|рожда|работа|движ)|что такое|откуда бер)|(^| )(неге|неліктен|не үшін)( |$)|қалай (пайда|түзіл|қалыпт|жұмыс)|деген не$|^why |^(кто|кем|кім|who|whose)( |$)|^как (приготов|починить|стать|заработ|выучить|вылеч|похуд)|^что лучше|^how (do i|can i|to) (?!get|go|reach)|^how (do|does|are|is) .*(form|work|born|made|happen|erupt|start|begin|move)/.test(low);
  if (why) return { is: 'why', id: explained(low) };
  if (!topicOf(low) && /^what (makes|causes) |^what (is|are) (a|an) \S+$/.test(low)) return { is: 'why', id: explained(low) };
  const what = /^what (is|are|causes) (a |an |the )?(\S+)( \S+)?$/.exec(low);
  return what && explained(low) ? { is: 'why', id: explained(low) } : null;
}
