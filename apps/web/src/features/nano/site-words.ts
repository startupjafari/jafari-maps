import type { Site } from './site-kinds';
import { KINDS } from './site-kinds';

export interface SiteAsk {
  /** `null`: it is clear that a place for something is looked for, but not for what the map counts. */
  kind: Site | null;
  town: string | null;
  /** "Where are schools missing" rather than "where to open one". */
  lack: boolean;
}

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}_])';
const any = (s: string, flags = 'iu') => new RegExp(`${L}(?:${s})${R}`, flags);

const OPEN = [
  '(?:где|куда|в\\s+каком\\s+(?:районе|месте)).*?(?:откры(?:ть|вать|л\\p{L}*)|построить|размест\\p{L}*|постав\\p{L}*|основать|строить|запустить|разместить)',
  '(?:лучш\\p{L}*|хорош\\p{L}*|подходящ\\p{L}*|удачн\\p{L}*)\\s+(?:мест\\p{L}*|район\\p{L}*|точк\\p{L}*)\\s+(?:для|под)',
  '(?:выбери|подбери|найди|посоветуй|подскажи)\\s+(?:мне\\s+)?(?:мест\\p{L}*|район\\p{L}*)\\s+(?:для|под|чтобы)',
  'қай\\s+жер\\p{L}*.*?(?:аш\\p{L}*|сал\\p{L}*|қой\\p{L}*|орналастыр\\p{L}*)|қайда.*?(?:аш\\p{L}*|сал\\p{L}*|қой\\p{L}*|орналастыр\\p{L}*)|(?:аш|сал)(?:у|уға)\\s+(?:үшін\\s+)?(?:ең\\s+)?(?:жақсы|қолайлы|тиімді)\\s+(?:жер|орын|аудан)',
  'where\\s+(?:to|should|can|could|would|is\\s+(?:it\\s+)?(?:the\\s+)?best(?:\\s+place)?(?:\\s+to)?)\\b.*?(?:open|put|place|build|start|set\\s+up|locate)',
  '(?:best|good|right|ideal)\\s+(?:place|location|spot|area|site|district)s?\\s+(?:for|to\\s+(?:open|put|build|start))',
];
const FAR = 'далеко|дальше|неблизко|далековато|долго|не\\s+дойти|алыс\\p{L}*|қашық\\p{L}*|шалғай\\p{L}*|far(?:ther|thest)?|long\\s+(?:way|walk)|remote|distant';
const LACK = any(
  'не\\s*хватает|нехватк\\p{L}*|недоста[её]т|недостаточно|дефицит\\p{L}*|мало|нет\\s+рядом|нужн[аы]?\\s+(?:нов\\p{L}+\\s+)?|жетіспе\\p{L}*|жетпе\\p{L}*|тапшы\\p{L}*|(?:lack|missing|shortage|short\\s+of|not\\s+enough|too\\s+few|need(?:s|ed)?\\s+(?:more|new)|underserved)\\p{L}*|' +
    FAR,
);
const WHERE = any('где|в\\s+каких?\\s+район\\p{L}*|қай\\s+(?:жер|аудан)\\p{L}*|қайда|where|wh(?:ich|at)\\s+(?:areas?|districts?|parts?)');
const OPENS = new RegExp(`${L}(?:${OPEN.join('|')})`, 'iu');
/** "I want to open a pharmacy": no place is asked for, and still it is what is meant. */
const WISH = any(
  '(?:хо(?:чу|тим|тел\\p{L}*|чется)|планиру\\p{L}*|дума(?:ю|ем)|собира(?:юсь|емся)|мечта(?:ю|ем)|реши(?:л|ла|ли)|намерен\\p{L}*)\\s+(?:\\p{L}+\\s+){0,3}(?:откры(?:ть|вать)|построить|запустить|поставить)|аш(?:қы\\p{L}*|пақ\\p{L}*|сам\\p{L}*|амын|айын|уды|уға|у\\s+(?:керек|ойым\\p{L}*))|(?:want|wanna|plan(?:ning)?|going|thinking|like|looking|hop(?:e|ing)|about|decided)\\s+(?:to|of|about)\\s+(?:open|opening|start|starting|launch|launching|set\\s+up|setting\\s+up)',
);
/** What makes a place good, and not what is missing there. */
const TERMS = any(
  '(?:где\\s+|с\\s+)?(?:(?:очень\\s+)?(?:мало|нет|без|поменьше|меньше|минимум\\p{L}*|небольш\\p{L}*|низк\\p{L}*)\\s+(?:\\p{L}+\\s+)?(?:конкур\\p{L}*|соперник\\p{L}*)|(?:конкур\\p{L}*)\\s+(?:\\p{L}+\\s+)?(?:мало|нет|поменьше|меньше|низк\\p{L}*))|(?:где\\s+|с\\s+)?(?:много|больше|побольше|хорош\\p{L}*|высок\\p{L}*|больш\\p{L}*)\\s+(?:\\p{L}+\\s+)?(?:жител\\p{L}*|людей|народ\\p{L}*|покупател\\p{L}*|клиент\\p{L}*|прохожих|проходимост\\p{L}*|поток\\p{L}*|населени\\p{L}*)|(?:бәсекелес\\p{L}*|бәсеке\\p{L}*)\\s+(?:аз|жоқ|төмен|көп\\s+емес)|(?:халық|халқы|адам\\p{L}*|тұрғын\\p{L}*|сатып\\s+алушы\\p{L}*)\\s+(?:көп|тығыз)|(?:(?:where\\s+there\\s+(?:are|is)|with|without|having|has)\\s+)?(?:(?:not\\s+many|few(?:er|est)?|no|little|less|low|without|not\\s+much|any)\\s+)(?:\\p{L}+\\s+)?(?:compet\\p{L}*|rivals?)|(?:(?:where\\s+there\\s+(?:are|is)|with|and)\\s+)?(?:many|more|lots?\\s+of|a\\s+lot\\s+of|plenty\\s+of|enough|high|heavy)\\s+(?:\\p{L}+\\s+)?(?:people|residents|customers|clients|population|traffic|footfall|passers-?by)',
  'giu',
);
/** Only of a business: a tent is put up as well. */
const BUSINESS = any('откры(?:ть|вать)|open|аш(?:у|ам|қан|сам|уға)\\p{L}*|бизнес\\p{L}*|business');

const FILLER = any(
  [
    'хочу|хотим|хотел\\p{L}*|хочется|планиру\\p{L}*|думаю|думаем|собираюсь|собираемся|мечтаю|мечтаем|решил\\p{L}*|намерен\\p{L}*|я|мы|далеко|дальше|неблизко|далековато|долго|идти|ходить|добираться|ехать|дойти|от|до|дома|люди|жители|дети|детям|живут|самое|самый|больше|есть|такое|такой|там|этого|небольш\\p{L}*|маленьк\\p{L}*|где|куда|лучше|лучшее|лучший|хорошее|хороший|подходящее|удачное|всего|место|места|мест|район|районы|районе|районах|в каком|в каких|каких|каком|можно|нужно|надо|стоит|мне|нам|бы|открыть|открывать|построить|поставить|ставить|строить|основать|запустить|разместить|размещать|новую|новый|новое|новые|свою|свой|своё|ещё|еще|одну|один|одно|для|под|чтобы|выбери|подбери|найди|посоветуй|подскажи|городе|города|город|не хватает|нехватка|недостаёт|недостает|недостаточно|дефицит|мало|нужна|нужны|нужен|жителям|людям|бизнес|пожалуйста|выгоднее|выгодно|сейчас|и|а|у|на|по|с',
    'ашқы\\p{L}*|ашпақ\\p{L}*|келеді|келіп|тұр|тұрғындар\\p{L}*|адамдар\\p{L}*|ойым\\p{L}*|алыс\\p{L}*|қашық\\p{L}*|шалғай\\p{L}*|тауып|тап|табыңыз|бер|берші|беріңіз|жерді|жерлер\\p{L}*|ауданды|аудандар\\p{L}*|ауданын\\p{L}*|орынды|көрсет\\p{L}*|ұсын\\p{L}*|мен|біз|қай|қайда|жерде|жерге|жерден|жер|орын|аудан|ауданда|ауданға|ашу|ашуға|ашқан|ашсам|ашамын|ашам|салу|салған|салсам|қою|қойған|орналастыру|үшін|ең|жақсы|дұрыс|қолайлы|тиімді|болады|болар|керек|жаңа|бір|маған|бізге|жетіспейді|жетіспейтін|жетпейді|тапшы|қаласында|қаласы|қалада',
    'want|wanna|planning|plan|going|thinking|about|like|looking|hope|hoping|decided|opening|starting|start|launch|far|farther|farthest|long|way|walk|from|people|residents|children|kids|live|living|find|pick|choose|suggest|show|neighbou?rhoods?|remote|distant|am|and|with|where|to|should|can|could|would|i|we|is|it|the|best|better|good|right|ideal|place|places|location|spot|area|areas|site|district|districts|for|open|put|build|start|set up|locate|a|an|new|my|our|another|of|are|there|not|enough|lacking|lacks|lack|missing|shortage|too few|too|few|short|which|what|part|parts|need|needs|needed|more|city|town|do|does|have|has|underserved|please',
  ].join('|'),
  'giu',
);

export function readSiteText(text: string): SiteAsk | null {
  const s = ` ${` ${text.replace(/[«»"“”?!.,;:()]/g, ' ').replace(/\s+/g, ' ')} `.replace(TERMS, ' ').replace(/\s+/g, ' ').trim()} `;
  const lack = LACK.test(s) && WHERE.test(s);
  const wish = WISH.test(s);
  if (!lack && !wish && !OPENS.test(s)) return null;
  const found = (Object.entries(KINDS) as [Site, (typeof KINDS)[Site]][]).find(([, k]) => any(k.words).test(s));
  if (!found) return !lack && BUSINESS.test(s) && OPENS.test(s) ? { kind: null, town: null, lack } : null;
  const [kind, k] = found;
  const rest = s
    // New York and Новый Уренгой are names.
    .replace(/(?<!\p{L})(New|Нов\p{L}{2,3}) (?=\p{Lu})/gu, '$1_')
    .replace(any(k.words, 'giu'), ' ')
    .replace(FILLER, ' ')
    // Twice: words that stood together share the space between them.
    .replace(FILLER, ' ')
    .replace(new RegExp(`${L}(?:в|во|in|at|near|возле|около|рядом)(?=\\s)`, 'giu'), ' ')
    .replace(/[\s_]+/g, ' ')
    .trim();
  // More words than a name has: something else is asked.
  if (rest.split(' ').length > 4) return null;
  return { kind, town: rest || null, lack: lack && !wish };
}
