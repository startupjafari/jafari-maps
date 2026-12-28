import type { Language, LngLat } from '@jafari/maps';
import type { NanoDict } from '../../i18n/nano';
import { api, isAbort, search } from '../../lib/api';
import { datasets } from '../../lib/data';
import { capitalByCode, capitalOf } from './capitals';
import { placesOf } from './kinds';
import { bases, fold, misspelt, namedAs, remember, spot, spotWell, type Spotted } from './names';
import { foreign, senseOf } from './sense';
import { slip } from './slip';
import { slipped, TOPIC_WORDS, topicOf } from './topics';

export { topicOf };

export type Topic = keyof NanoDict['topics'];
export type Action = 'fly' | 'show' | 'tour' | 'compare' | 'route' | 'report';
export interface Plan {
  do: Action;
  places: string[];
  topic: Topic | null;
}
/** A question that Jafari Nano has recognized; the answer to it comes from the data, as to those that are read by rules. */
export type Ask = 'risk' | 'pack' | 'people' | 'height' | 'higher' | 'far' | 'quake' | 'rank' | 'why';
export interface Understood {
  plan: Plan | null;
  /** It is a question about the places of the plan. */
  ask?: Ask;
  /** Milliseconds of Jafari Nano; `null`: it was not asked or did not answer, and the plan was made by the rules below. */
  ms: number | null;
  /** `null`: nobody has asked it. */
  down: boolean | null;
}

const ACTION_WORDS: readonly [Action, RegExp][] = [
  ['report', /құжат|кужат|принтер|распечат|досье|printable|fact ?sheet|downloadable|summary (?:for|of|on)|отч[её]т|справк[уаеи]|(?<![а-яё])(?:документ|сводк)|pdf|пдф|есеп|есебі|анықтама|report(?!er)/],
  ['compare', /сравн|сопостав|отлича|разниц|салыстыр|айырма|compar|contrast|side by side|(?<![a-z])(?:vs|versus)(?![a-z])|differ|(?<![а-яё])против(?![а-яё])|[а-яё]ее,? чем(?![а-яё])|(?<=er )than(?![a-z])|(?<![a-z])(?:bigger|larger|smaller|higher|lower)(?=\s+\S+\s+than)|sets(?=.*apart)|асып (?:кет|түс)|(?<![a-z])(?:more|less|fewer)(?![a-z])(?=.*(?<![a-z])than(?![a-z]))|(?<![а-яё])(?:больше|меньше|чаще|реже)(?=[ ,].*чем(?![а-яё]))|(?<![а-яёәғқңөұүһі])(?:көп|аз|үлкен|кіші|биік|жылы|суық|ыстық|таза|лас|үлкенірек|[а-яёәғқңөұүһі]+р[ае][кқ])\s+(?:па|пе|ба|бе|ма|ме)(?![а-яёәғқңөұүһі])(?=.+(?:па|пе|ба|бе|ма|ме)(?:[\s?!.]|$))|қарағанда|(?<![а-яё])что (?:больше|меньше|выше)|(?:где|какой город|какая страна) (?:тепл|холодн|жарч|больше|выше)|which (?:one )?is|қайсысы|қай жер(?:де)? (?:жылы|суық|ыстық)|(?:где|что|кто|какой|какая|which|who)(?=.*(?<![а-яёa-z])(?:или|or)(?![а-яёa-z]))/],
  ['route', /маршрут|(?<![а-яё])(?:до|про|по|при)?ехать|добраться|(?<![а-яё])дорог[аиу]|(?<![а-яё])путь|на машине|на авто|(?<![а-яё])жол(?:ы|ын)?(?![а-яёәғқңөұүһі])|көлікпен|машинамен|(?<![а-яёәғқңөұүһі])бару(?!д)|жүремін|жүрем(?![а-яё])|жетем(?:ін)?|(?<![а-яё])(?:довез|доед|доеха)\S*|road trip|барамын|жетемін|route|directions?|(?<![a-z])drive|driving|by (?:car|road)|way (?:from|to)|get (?:from|(?=to \S+ from))|how far/],
  ['tour', /экскурси|(?<![а-яё])(?:тур|тура|туром|облети|облет|провези|прокати|покатай|свози|пробежимся|прокатимся|проедемся|пройд[её]мся)(?![а-яё])|путешеств|саяхат|аралат|аралап|аралай|аралайық|(?<![a-z])(?:tour|trip|journey)(?![a-z])|(?:walk|take|show|guide) (?:me|us) (?:through|around)(?![a-z])/],
];
/** Words that are not a part of a name. */
const FILLER = new RegExp(
  `^(?:${[
    'никогда|(?:ближайш|недавн|последн|предстоящ|чист|грязн|тепл|свеж|опасн|сам|текущ|сегодняшн)(?:ий|ый|ая|яя|ое|ее|ие|ые|их|ых|его|ого|ую|юю)|наконец|наконец-то|пару|самое|запуск[иаов]*|лесные|лесных|природные|подземные|снежный|снежные|сильные|сильных|крупные|мощные|активных|действующих|космические|пассажирские|тропические|атомных|покров|когда|кто|почему|сколько|назови|подскажи|напомни|перелети|ткни|переместись|прокрути|аспанда|басымыздан|деген|соны|гой|ғой|покажь|перейди|перейдите|перейдем|понедельник|вторник|среду|четверг|пятницу|субботу|воскресенье|выведи|выведите|вывести|отобрази|отобразить|включи|включите|слушай|слушайте|смотри|скажи|скажите|эй|покажи|показать|покажите|покажешь|лети|летим|летите|слетай|слетаем|полетели|полететь|полетим|полет[аы]?|перелет|открой|откройте|найди|найти|где|куда|откуда|сейчас|теперь|сегодня|какие|какой|какая|какое|есть|сделай|сделайте|составь|подготовь|построй|проложи|создай|нужен|нужна|нужно|надо|хочу|хочется|хотел|хотела|хотелось|бы|посмотреть|посмотрим|посмотри|увидеть|глян(?:ем|уть|ь|ьте)|взглянуть|как|мне|меня|нас|нам|мы|я|что|чем|чего|там|тут|здесь|и|а|ну|же|ли|или|но|то|в|во|на|по|из|от|до|к|ко|над|под|про|с|со|о|об|обо|у|за|для|при|это|этому|этом|этой|эту|этот|этим|месту|место|месте|места|мир|мира|мире|миру|весь|всем|всей|все|всё|всех|давай|давайте|можешь|можете|можно|могу|пожалуйста|плиз|пжлст|пжл|поехали|поедем|поехать|едем|махн[её]м|отправимся|отвези|перенеси|перемести|приблизь|находится|находятся|расположен|расположена|идет|идёт|лежит|был|была|будет|бывает|происходит|происходят|запускают|извергаются|извергается|действующие|активные|больше|меньше|выше|сколько|карта|карту|карте|картах|лес|леса|сначала|потом|затем|после|между|городам|города|город|городе|страна|страну|стране|ещё|еще|снова|очень|сильно|сильный|последние|последних|объекты|атомные|тепловые|высоты|свысока|ехать|времени|далеко|щас|ща|сейчас-то|же|вообще|вот|этот|прям|прямо|типа|короче|блин|давай-ка|покаж|покажь|покажы|покашь|покажи-ка|глянь-ка|подкинь|закинь|доставь|свози|интересно|хотелось|хотим|любопытно|выглядит|выглядят|сверху|воздуха|сбоку|космоса|спутника|лучше|просто|только|тоже|также|очереди|порядку|ка|там-то|туда|оттуда|тебя|тебе|вас|вам|нибудь|какой-нибудь|что-нибудь|где-нибудь|либо|недавно|неделю|неделе|неделя|месяц|вчера|завтра|день|дня|дней|утром|вечером|ночью|случилось|произошло|творится|бушует|бушуют|пролетает|пролетают|летит|летят|видно|небе|небо|ближайший|следующий|чище|ближе|самых|самые|рядом|возле|около|вокруг|порядке|будут|быть|были|было|есть|имеется|нас|наш|наша|давно|опять|уж|знаешь|расскажешь|покажете|ли|можно|большой|большая|большие',
    'ұшыру\\S*|су|орман|күшті|белсенді|мұхит\\S*|теңіздегі|теңізде|жердің|жердегі|ғарыш|ғарышқа|ғарышта|ғарыштағы|планетаның|планетадағы|бүкіл|барлық|дүние|дүниежүзі|дүниежүзіндегі|дүйсенбі|сейсенбі|сәрсенбі|бейсенбі|жұма|сенбі|жексенбі|ол|екенін|салшы|салып|берші|шығаршы|шығар|картаға|тыңда|айтшы|көрсет|көрсетші|көрсетіңіз|көрсетіңізші|ұш|ұшайық|ұшып|барайық|барайын|апар|апаршы|қайда|қайдан|қазір|бүгін|қай|қандай|қалай|қанша|қаншалықты|бар|ма|ме|ба|бе|па|пе|жерде|жерге|жерден|жер|жаса|жасап|жасашы|бер|берші|маған|бізге|мен|бен|пен|және|осы|бұл|сол|туралы|бойынша|дейін|үстінде|үстіндегі|көргім|көру|келеді|барғым|керек|картаны|картада|әлем|әлемде|әлемдегі|атқылап|жатқан|жатыр|жатырған|тұр|тұрады|жауып|болып|соғып|ашшы|аш|тап|табыңыз|өтінемін|алдымен|содан|кейін|одан|ұшыру|ұшырулар|ұшырылады|адам|ал|корсет|корсетш|корсетші|корсетши|көрсетіп|жіберші|жібер|апарып|көрсетсең|көрсетсеңші|казир|қазірде|калай|кайда|кандай|орналасқан|жақтан|жақта|маңында|маңайында|жақын|арада|кезде|соңғы|келесі|болды|болады|бола|болған|жатса|келе|келе-ме|жақындап|шықты|шыққан|шығып|қосшы|қос|қосып|жібере|өзі|енді|онда|сонда|тағы|кезекпен|ретімен|екен|деген|осында|мына|мынау|білесің|білесіз|күні|күн|апта|аптада|таза|лас|ірі|әуеден|аспаннан|ғарыштан|үстінен|жоғарыдан|аспанындағы|аспанында|шақырым|қашан',
    "never|ever|always|often|finally|been|золотом[уе]|кольц[оу]|search|visit|march|april|june|july|august|september|october|november|december|january|february|clue|recommend|suggest|who|whose|why|swing|gimme|landing|flying|folks|help|pick|monday|tuesday|wednesday|thursday|friday|saturday|sunday|january|february|april|june|july|august|september|october|november|december|christmas|easter|hey|listen|say|tell|visit|show|me|us|fly|flying|take|bring|go|going|let|let's|lets|to|find|open|where|where's|is|it's|are|it|its|there|here|now|right|today|currently|in|into|of|the|on|over|above|at|from|for|and|or|a|an|any|about|make|create|prepare|give|need|want|wanna|i|i'd|i'm|i'll|we|you|would|could|can|like|love|please|pls|this|that|place|places|city|country|world|all|what|what's|whats|how|how's|do|does|did|get|see|look|zoom|big|bigger|smaller|between|with|than|first|then|next|after|finally|by|much|many|happening|erupting|active|upcoming|latest|recent|strong|sites?|cover|map|up|some|raining|snowing|there's|which|forest|nuclear|yo|whats|wheres|just|over|me|onto|yet|today|tonight|tomorrow|tmrw|week|weekend|month|lately|recently|anything|something|anywhere|somewhere|any|there'?s|been|has|have|had|was|were|happened|heading|coming|hit|near|around|close|by|ok|okay|really|quick|quickest|fastest|best|way|look|looks|like|wonder|curious|above|space|sky|instead|also|too|still|if|when|will|should|my|our|us|got|get|put|live|night|check|see|seeing|curr?ently|guys|thanks|spot|area|region|current|status|scale|side|against|start|finally|lastly|begin|heavy|big|bad|on",
  ].join('|')})$`,
);
/** A kind of places to be named one by one, or a place that is meant and not named: these are for the model. */
const KIND = /столиц|астанас|астанала|capital|(?<![а-яё])сам(?:ый|ая|ое|ые|ых|ым)(?![а-яё])|(?<![а-яёәғқңөұүһі])ең(?![а-яёәғқңөұүһі])|(?<![a-z])(?:highest|biggest|largest|longest|deepest|famous|great|greatest|best|tallest|most)(?![a-z])|велик|известн|знаменит|крупнейш|главн|ұлы|үлкен|әйгілі|чудес|кереме|wonder|город(?:а|ам|ов|ами)(?![а-яё])|қалалар|cities|вершин|шыңдар|peaks|summits|mountains|стран(?:ы|ам)(?![а-яё])|елдер|countries|родин/i;
/** What is said of a name and written small beside it. */
const GENERIC = /^(?:озер[оауе]|гор[аыуе]|рек[аиуе]|остров\S*|пустын\S+|море|моря|вулкан|водопад\S*|каньон\S*|полуостров\S*|пролив\S*|залив\S*|теңізі\S*|шыңы\S*|көлі\S*|тауы\S*|тауларын\S*|өзені\S*|мұнарасы\S*|көпірі\S*|шөлі\S*|аралы\S*|lake|mount|river|island|sea|desert|bay|gulf|falls|океан\S*|мұхит\S*|ocean)$/i;
/** A small word inside a name. */
const LINK = /^(?:of|the|de|da|do|dos|del|della|di|la|le|les|van|von|der|den|el|al|los|las|upon|under|ди|де|дель|ла)$/;
/** "Ростов на Дону" is one name, "Глянем на Мальдивы" is not. */
const RIVERS = /^(?:Дону|Амуре|Майне|Одере)$/;
/** "And" inside a name does not part it. */
const PAIRS = /(босни\S*|тринидад\S*|антигуа|bosnia|trinidad|antigua) (?:и|and|мен|және) (?=\S)/gi;
const JOINT = '\u2060';
const PARTS = /[,;:→?!]|\s[-–—]\s|\s(?:и|или|либо|потом|затем|and|or|then|vs\.?|versus|мен|бен|пен|және|әлде|немесе)(?=\s)/i;
const ENDS = /[,;:→?!]|\s[-–—]\s|\s(?:и|или|либо|потом|затем|в|во|до|из|на|с|со|от|к|and|or|then|vs\.?|versus|to|with|than|from|мен|бен|пен|және|әлде|немесе)(?=\s)/i;
const LOWER = 'а-яёәғқңөұүһіa-z';
const UPPER = 'А-ЯЁӘҒҚҢӨҰҮҺІA-Z';
const CAPITAL = new RegExp(`^[${UPPER}][${LOWER}]`);

/** A name as it may stand in the index: "в Астане" and "Астанада" are both Астана. The word as it is comes first. */
export function forms(name: string): string[] {
  const cut = (word: string) => {
    const put = (end: RegExp, ...to: string[]) => (end.test(word) ? to.map((x) => word.replace(end, x)) : []);
    return [
      word,
      ...put(/у$/, 'а', ''), ...put(/ю$/, 'я', 'ь'), ...put(/(?<=[аяоуюеи])е$/, 'й'), ...put(/е$/, 'а', '', 'я'), ...put(/ии$/, 'ия'), ...put(/и$/, 'ь', 'я', 'а'), ...put(/ы$/, 'а'), ...put(/ой$/, 'а'), ...put(/ей$/, 'я'), ...put(/а$/, ''), ...put(/я$/, 'й', 'ь'), ...put(/ом$/, ''), ...put(/ем$/, 'ь', 'й'), ...put(/ах$/, 'ы', 'и'), ...put(/ях$/, 'и'), ...put(/(?<=ин|льп)$/, 'ы'),
      ...put(/(?:[дт][аеә]ғ[ыі]|[дт][аеә]г[ыі]|[дт][аеә]|[ғгқк][аеә]|[дтн][ыі]ң|[дтн][ыі]|[дтн][ае]н)$/, ''),
    ];
  };
  const good = (list: string[]) => [...new Set(list)].filter((x) => x === name || x.length > 2);
  const at = name.lastIndexOf(' ');
  if (at < 0) return good(cut(name)).slice(0, 5);
  // The words before the last one are adjectives: "Новой Зеландии", "Нижнем Новгороде".
  const before = name.slice(0, at);
  const last = cut(name.slice(at + 1));
  const as = before
    .replace(/(?<=[а-яё]{2})(?:ой|ую)(?=\s|$)/g, 'ая')
    .replace(/(?<=[а-яё]{2})(?:ей|юю)(?=\s|$)/g, 'яя')
    .replace(/(?<=[а-яё]{2})(?:ого|ому|ом)(?=\s|$)/g, 'ый')
    .replace(/(?<=[а-яё]{2})(?:его|ему|ем)(?=\s|$)/g, 'ий');
  return good([name, ...(as === before ? [] : last.map((x) => `${as} ${x}`)), ...last.map((x) => `${before} ${x}`)]).slice(0, 6);
}

/** Known places of a request, also with a slip of the finger. */
export const isPlain = (word: string) => FILLER.test(word) || KIND.test(word);
export const seen = (text: string): Spotted[] => spotWell(text, (w) => FILLER.test(w) || KIND.test(w) || GENERIC.test(w) || TOPIC_WORDS.some(([, r]) => r.test(w)) || ACTION_WORDS.some(([, r]) => r.test(w)) || !!slipped(w));

/** Mountains that are asked whether they are awake. */
const VOLCANO = /этн[аыуе]|везуви|фудзи|килауэа|попокатепетл|кракатау|мауна.?лоа|ключевск|шивелуч|безымянн|эйяфьят|стромболи|мерапи|etna|vesuvius|fuji|kilauea|popocat|krakat|mauna loa|merapi|stromboli|yellowstone|йеллоустон|sakurajima|сакурадзима/i;

interface Read {
  plan: Plan | null;
  /** Every word was either known or a name: there is nothing left to ask a model about. */
  sure: boolean;
  /** The action that is named, also when it has too few places. */
  asked: Action | undefined;
  /** Words are left that nobody knows. */
  strange: boolean;
  /** Places are meant that are not named. */
  kind: boolean;
  /** Words beside the places that say something nobody has read: "страшно ли гулять по Каракасу". */
  left: string[];
}

/** What another place may lie in. */
const AROUND = new Set(['land', 'continent', 'region', 'state', 'islands', 'mountains']);
/** "… in northern Norway" after the town, "Перудегі …" before it. */
function within(text: string, p: Spotted, i: number): boolean {
  if (i === 0) return /(?:[дт][аеә][ғг][ыі]|[дтн][ыі]ң)$/.test(text.slice(p.start, p.end)) && /^\s+(?:\S+\s+){0,2}$/.test(text.slice(p.end).replace(/[A-ZА-ЯЁӘҒҚҢӨҰҮҺІ].*$/, ''));
  // "Boulder, Colorado".
  if (['land', 'state'].includes(p.of.is) && /^[^,]*(?<!\p{L})\p{Lu}[\p{L}’'-]+(?:\s+\p{Lu}[\p{L}’'-]+)*,\s*$/u.test(text.slice(0, p.start)) && /^\s*(?:[?.!]|$|\p{Ll})/u.test(text.slice(p.end))) return true;
  return /(?:^|[\s,])(?:в|во|на|in|on|of)\s+(?:the\s+)?(?:[а-яёa-z]+\s+)?$/i.test(text.slice(0, p.start)) && !/(?:^|\s)(?:и|and|или|or)\s+(?:\S+\s+){0,2}$/.test(text.slice(0, p.start));
}

/** Simple requests without a model. Names stay in the case they were written in: the search finds most of them. */
export function readSimply(text: string): Read {
  const low = text.toLowerCase();
  // "Ыстықкөл" is not about heat.
  const topic = topicOf(seen(text).reduceRight((s, p) => `${s.slice(0, p.start)} ; ${s.slice(p.end)}`, low)) ?? (/(?<![a-z])active|(?<![а-яё])(?:активен|активн|действу|просыпа|спит)|белсенді|оянд/.test(low) && VOLCANO.test(text) ? 'volcanoes' : null);
  // "Ну это самое" is a pause and not "the most".
  const kind = KIND.test(text.replace(/(?<![а-яё])(?:это|то|в) сам(?:ое|ый раз)(?![а-яё])(?!\s+[а-яё]+(?:ое|ый|ая))/gi, ' '));
  const slipOf = TOPIC_WORDS.some(([, r]) => r.test(low)) ? null : slipped(text)?.word;
  let asked = ACTION_WORDS.find(([, r]) => r.test(low))?.[0];
  // What names a topic or an action is not a part of a name, also when it is two words: it parts them.
  const spotted = seen(text);
  let rest = spotted.reduceRight((s, p, i) => `${s.slice(0, p.start)}\uE000${i}\uE000${s.slice(p.end)}`, text);
  rest = rest.replace(PAIRS, (m) => m.replaceAll(' ', JOINT));
  if (slipOf) rest = rest.replace(new RegExp(slipOf, 'i'), ' ');
  rest = [...TOPIC_WORDS, ...ACTION_WORDS].reduce((s, [, r]) => s.replace(new RegExp(`[${LOWER}-]*(?:${r.source})[${LOWER}]*`, 'gi'), ' ; '), rest);
  // "Лондон ба, Париж бе?"
  if (/\s(?:ба|бе|ма|ме|па|пе)\s*,.*\s(?:ба|бе|ма|ме|па|пе)(?:\s|[?!.]|$)/i.test(text)) asked ??= 'compare';
  // "Астанадан Алматыға": the way begins with the word that ends so.
  const kazakh = !/(?:^|\s)(?:из|от|from)\s/i.test(text);
  if ((asked === 'route' || !asked) && kazakh) rest = rest.replace(new RegExp(`([${UPPER}][${LOWER}]*[дтн][ае]н)\\s+(?=[${UPPER}])`), '$1, ');
  const several = asked === 'compare' || asked === 'route' || asked === 'tour' || /(?:^|\s)(?:из|от)\s.+\s(?:в|во|до|на)\s|(?:^|\s)from\s.+\sto\s/i.test(text);
  /** Begins a sentence and goes on in small letters: a word and not a name, when there are names further on. */
  const opens = (w: string) => {
    const i = text.indexOf(w);
    return /(?:^|[.!?…]\s*)$/.test(text.slice(0, i)) && /^\s+[а-яёәғқңөұүһіa-z]/.test(text.slice(i + w.length)) && !/^\s+(?:и|and|мен|бен|пен|және|или|or|vs|в|во|in|қаласы|көлі)\s/.test(text.slice(i + w.length));
  };
  const left = rest.replace(/\uE000\d+\uE000/g, ' ').replace(/[?!.,;:«»"“”()]/g, ' ').split(/\s+/).filter((w) => w.length > 2 && !FILLER.test(w.toLowerCase()) && !KIND.test(w) && !GENERIC.test(w));
  let strange = false;
  let small = false;
  const named: { name: string; at: number; known?: Spotted }[] = [];
  const add = (words: string[]) => {
    const said = words.join(' ').replaceAll(JOINT, ' ');
    // "Зайсан көлінің" is Зайсан көлі.
    const name = said.replace(/(?<=\s(?:көл|теңіз|тау|шың|өзен|шөл|арал)[іы])н\S*$/, '');
    if (name.length > 1) named.push({ name, at: text.indexOf(said) });
  };
  for (const part of rest.split(several ? ENDS : PARTS).flatMap((p) => p.split(/(\uE000\d+\uE000)/))) {
    const place = /^\uE000(\d+)/.exec(part);
    if (place) {
      const known = spotted[Number(place[1])]!;
      named.push({ name: known.name, at: known.start, known });
      continue;
    }
    const list = part.replace(/[?!.«»"“”()]/g, ' ').split(/\s+/).filter(Boolean);
    const known = (w: string) => FILLER.test(w.toLowerCase()) || (KIND.test(w) && !GENERIC.test(w));
    // The first word of a sentence is written with a capital letter too.
    const names = list.map((w) => CAPITAL.test(w) && !known(w) && !(spotted.length && !text.slice(0, text.indexOf(w)).trim() && !/^\S+\s*(?:,|-|–|—|(?<=\s)(?:и|and|мен|бен|пен|және|или|or|vs|в|во|in)\s)/i.test(text.trim())));
    const first = names.indexOf(true);
    const end = names.lastIndexOf(true);
    let kept: string[];
    if (first >= 0) {
      // "Озеро Балхаш", "Каспий теңізі".
      const from = first > 0 && GENERIC.test(list[first - 1]!) ? first - 1 : first;
      const to = GENERIC.test(list[end + 1] ?? '') ? end + 1 : end;
      kept = [];
      // "Rostov-on-Don" and "Isle of Man" are one name; any other small word stands between two.
      for (const [i, w] of list.slice(from, to + 1).entries()) {
        if (names[from + i] || GENERIC.test(w) || LINK.test(w) || (/^на$/i.test(w) && RIVERS.test(list[from + i + 1] ?? ''))) kept.push(w);
        else {
          add(kept);
          kept = [];
          if (!known(w) && !spotted.length) strange = true;
        }
      }
      if (!spotted.length && list.some((w, i) => (i < from || i > to) && !known(w))) strange = true;
    } else {
      kept = list.filter((w) => !known(w));
      // Beside a place that is known they are only words: "а че там в сеуле".
      if (spotted.length) kept = [];
      if (kept.length) small = true;
    }
    add(kept);
  }
  // Small words beside names that stand out are words, not names.
  if (spotted.length && named.some((n) => !n.known)) strange = true;
  for (const n of [...named]) if (!n.known && !n.name.includes(' ') && named.some((o) => o !== n && (o.known || CAPITAL.test(o.name))) && opens(n.name)) named.splice(named.indexOf(n), 1);
  let list = named.some((n) => CAPITAL.test(n.name)) ? named.filter((n) => /[A-ZА-ЯЁӘҒҚҢӨҰҮҺІ]/.test(n.name)) : named;
  if (list.length < named.length) strange = true;
  // "Куско в Перу", "Перудегі Куско": the country only tells where the town lies.
  if (list.length === 2 && !several) {
    const outer = list.findIndex((n, i) => n.known && AROUND.has(n.known.of.is) && !(list[1 - i]!.known && AROUND.has(list[1 - i]!.known!.of.is)) && within(text, n.known, i));
    if (outer >= 0) list = [list[1 - outer]!];
  }
  // "В Алматы из Астаны".
  if (list.length === 2 && several && list[1]!.at > 0 && /(?:^|\s)(?:из|от|from)\s+$/i.test(text.slice(0, list[1]!.at)) && !/(?:^|\s)(?:из|от|from)\s+$/i.test(text.slice(0, list[0]!.at)) && asked !== 'compare') list = [list[1]!, list[0]!];
  // "Таразға Алматыдан".
  if (list.length === 2 && list[1]!.known?.role === 'from' && list[0]!.known?.role !== 'from' && asked !== 'compare' && asked !== 'tour') list = [list[1]!, list[0]!];
  const way = list.length === 2 && list[0]!.known?.role === 'from' && (list[1]!.known?.role === 'to' || !list[1]!.known);
  const places = [...new Set(list.map((n) => n.name))].slice(0, 6);
  if (!asked && places.length > 1) {
    if (/(?:^|\s)(?:или|or|әлде|немесе)\s/i.test(text)) asked = 'compare';
    else if (places.length === 2 && (several || way) && !topic) asked = 'route';
  }
  const action: Action = asked && (asked === 'report' || places.length > 1) ? asked : places.length > 1 ? 'tour' : topic ? 'show' : 'fly';
  const plan: Plan | null = places.length || (action === 'show' && topic) || action === 'report' ? { do: action, places, topic: action === 'report' || action === 'route' ? null : topic } : null;
  // An action that has fewer ends than it needs was not read to its end.
  const whole = !asked || asked === 'report' || places.length > 1;
  return { plan, asked, strange: strange || small, kind, left, sure: !!plan && !strange && !small && !kind && whole && !(asked === 'route' && places.length > 2) };
}
export const guess = (text: string): Plan | null => readSimply(text).plan;

/** Words to a person and not to a map. */
const TALK = /^(?:(?:ну|а|о|ой|эй|oh|well|so|ok)[\s,]+)*(?:привет|здравствуй|здаров|здоров[оа]|хай(?![а-яё])|салют|добр(?:ый|ое|ой) (?:день|утро|вечер)|пока(?!ж)|до свидания|спасибо|спс|благодар|кто ты|ты (?!мож|зна|покаж|смож|скаж)\S+|как дела|как тебя|как жизнь|расскажи (?:мне )?(?:анекдот|сказк|шутк|стих|что-нибудь|историю)|напиши|сочини|переведи|реши(?![а-яё])|посчитай|подскажи рецепт|рецепт|посоветуй|вызови|закажи|купи|позвони|спой|поставь (?:музык|будильник|таймер)|включи (?:музык|песн|свет)|молодец|круто|класс|супер|отлично|хорошо|понятно|ясно|ладно|сәлем|салем|ассалау|рақмет|рахмет|қалайсың|қалың қалай|қайырлы|сау бол|сен (?!көрсет)\S+|атың кім|жаз(?:ып)?\s|қалжың|ән |өлең|тамақ|керемет|жарайды|жақсы$|hello|hi(?![a-z])|hey(?: there)?[!.]?$|yo$|thank|thx|cheers|good (?:morning|evening|afternoon|night|job)|who are you|how are you|what(?:['’]?s| is) up|tell me a (?:joke|story)|sing |write (?!up)|translate|solve|bye|see you|play |order |book (?:me )?|buy |call |remind |you(?:['’]?re| are) |lol(?![a-z])|haha|ха-?ха|лол(?![а-яё])|nice(?: one)?$|great$|cool$|awesome|i love you|good$)/i;
/** What a map does not have, when no place and nothing of the map is named beside it. */
const NOT_OURS = /(?<![а-яё])(?:пицц|такси|доллар|евро(?![а-яё])|тенге|рубл|курс\S* валют|биткоин|рецепт|борщ|плов|фильм|сериал|песн|музык|стих|анекдот|шутк|сказк|код(?![а-яё])|программ|футбол|хокке|чемпион|матч|президент|министр|домашн\S* задан|уравнен|любовь|любишь|нравишь|скучно|настроени|смысл жизни|врач|болит|лекарств|кредит|работу|телефон|компьютер|ноутбук|новост)|(?<![а-яёәғқңөұүһі])(?:тамақ|рецепт|теңге|доллар|ән(?![а-яёәғқңөұүһі])|әнші|өлең|қалжың|әзіл|ойын|футбол|президент|үй тапсырма|көңіл|сүйемін|телефон|жаңалық)|(?<![a-z])(?:pizza|taxi|cab|uber|dollar|euros?|bitcoin|stock price|recipe|cook|movie|film|song|music|poem|joke|story|python|javascript|code|script|football|soccer|basketball|match|championship|president|minister|homework|equation|percent|plus|times|minus|love|meaning of life|hotel|tickets?|email|phone|alarm|timer|french|spanish|german word|news)(?![a-z])|\d\s*[+*/×÷=]\s*\d/i;

const HIGHEST = /(?:сам\S* высок\S*|высочайш\S*|наивысш\S*|высш\S*) (?:гор[ауыеой]{1,2}|вершин[ауыеой]{1,2}|пик[ауе]?|точк[ауеио]й?)(?![а-яё])|(?:гор[аыу]|вершин[аыу]) (?:выше|высотой больше) всех|крыш[аеиу] мира|(?:highest|tallest|biggest) (?:mountain|peak|summit|point)(?!s)|(?:roof|top) of the world|ең (?:биік|жоғары|үлкен) (?:шың|тау|нүкте)(?!дар|лар|лер)/i;
/** The whole Earth is no place beside others. */
const WHOLE = /^(?:the )?(?:earth|world|земл\S*|планет\S*|мир\S*|жер\S*|әлем\S*|дүние\S*)$/i;

/** What needs no model at all: a small one tells some of it wrongly although it is well known. */
function certain(text: string, lang: Language, simple: Plan | null): Plan | null {
  const land = simple?.do === 'fly' && simple.places.length === 1 ? simple.places[0]! : null;
  if (land && /столиц[аыуе](?![а-яё])|астанасы|(?<![a-z])capital(?![a-z])/i.test(text)) {
    const code = namedAs(land)?.code;
    const city = (code && capitalByCode(code, lang)) || capitalOf(forms(land), lang);
    if (city) return { do: 'fly', places: [city], topic: null };
  }
  // "The city where the Eiffel Tower is".
  const sight = simple?.places.length === 1 ? namedAs(simple.places[0]!)?.inside : null;
  const city = sight && /(?<![а-яё])(?:город|столиц)[а-я]*,? (?:\S+ )?(?:где|в котор|с(?![а-яё]))|в как(?:ом|ой) (?:городе|стране)|(?:what|which) city|city (?:where|with|that|of)|(?:тұрған|орналасқан|бар) қала|қай қала/i.test(text) ? namedAs(sight) : null;
  if (city) return { do: 'fly', places: [city.names[lang][0]!], topic: null };
  if (!simple?.places.some((p) => CAPITAL.test(p) && !WHOLE.test(p)) && !seen(text).length && HIGHEST.test(text)) return { do: 'fly', places: [PEAKS[0]!.names[lang]], topic: null };
  if (simple?.do === 'report' || simple?.do === 'route') return null;
  const all = placesOf(text.toLowerCase(), seen(text), lang);
  return all && { do: simple?.do === 'compare' ? 'compare' : 'tour', places: all.names, topic: all.topic ?? simple?.topic ?? null };
}

const isPlan = (v: unknown): v is Plan => !!v && typeof v === 'object' && Array.isArray((v as Plan).places) && typeof (v as Plan).do === 'string';

/** The last request, for what goes on from it. */
export interface Before {
  text: string;
  plan: Plan;
}
/** Long words about the last request; the short ones are read without a model (dialogue.ts). Others are not told of it: it would mix into them. */
const GOES_ON = /(?:^|\s)(?:то же|та же|тот же|те же|такое же|такой же|такую же|вместо|оттуда|там|туда|его|её|ее|их|этого|этой|этом|а если|кроме|без|убери|same|instead|there|them|it|that|those|without|drop|remove|except|орнына|сонда|сондай|онда|одан|содан|оны|оларды|дәл солай|тура сондай)(?=[\s,.?!]|$)/i;

/** Words that may be a name nobody has told of: with a capital letter, after a preposition, with a Kazakh ending or alone. */
function unknown(text: string, lang: Language): string[] {
  if (text.split(/\s+/).length < 9 && senseOf(fold(text), 0) === 'none') return [];
  const kazakh = lang === 'kk' || /[әғқңөұүһі]/i.test(text);
  const { left, plan } = readSimply(text);
  const known = seen(text).length;
  const all = [...text.matchAll(/\p{L}[\p{L}’'-]+(?:-\p{L}+)*/gu)];
  const out: string[] = [];
  for (const [i, m] of all.entries()) {
    const word = m[0];
    if (word.length < 4 || !left.includes(word) || topicOf(word) || ACTION_WORDS.some(([, r]) => r.test(word.toLowerCase()))) continue;
    const before = all[i - 1]?.[0].toLowerCase() ?? '';
    // "The highest" is not the town that is called High.
    if (/^(?:сам(?:ый|ая|ое|ые|ых|ым|ую|ой)|ең|most)$/.test(before)) continue;
    const great = /^\p{Lu}/u.test(word) && i > 0;
    if (!great && !/^(?:в|во|на|из|до|от|над|под|возле|около|in|to|from|over|near|at|around|for)$/.test(before) && i > 0 && !(kazakh && /(?:[дт][аеә]н?|[ғгқк][аеә]|[дтн][ыіи][ңн]?)$/.test(word)) && (known || left.length > 3)) continue;
    const next = all[i + 1]?.[0];
    if (next && left.includes(next) && text.slice(m.index + word.length, all[i + 1]!.index) === ' ') out.push(`${word} ${next}`);
    out.push(word);
  }
  // "жылыойда": what is certainly read already needs no search.
  return plan && !left.length ? [] : [...new Set(out)].slice(0, 5);
}
/** These are looked for by a bare name with small letters too; a village is called as any word may be. */
const GREAT = new Set(['country', 'region', 'city', 'town', 'peak', 'volcano', 'lake', 'island', 'national_park', 'waterfall', 'glacier']);
/** Names that are not in the list of names.ts are looked for in the index, and are read from now on as the ones that are. */
export async function meet(text: string, lang: Language, signal: AbortSignal): Promise<void> {
  const dataset = datasets.get().current?.id;
  const words = dataset ? unknown(text, lang) : [];
  if (!words.length) return;
  try {
    await Promise.all(words.map(async (word) => {
      const said = new Set([...forms(word), ...bases(fold(word))].map((x) => fold(x)).filter((x) => x.length > 2));
      for (const q of [...new Set([word, ...forms(word).slice(1, 4)])]) {
        const hit = (await search({ q, lang, limit: 6, dataset: dataset! }, signal)).find((h) => GREAT.has(h.class) && said.has(fold(h.name)) && h.score > 0.6);
        if (hit) return remember(hit.name);
      }
    }));
  } catch (e) {
    if (isAbort(e)) throw e;
  }
}

/** Of what the index of the map has, these are what people mean by a bare name. */
const NOTABLE = new Set(['country', 'region', 'district', 'city', 'town', 'village', 'suburb', 'peak', 'volcano', 'river', 'lake', 'reservoir', 'glacier', 'mountain_pass', 'airport', 'island', 'national_park', 'waterfall', 'sea', 'ocean', 'attraction', 'monument', 'park_poi', 'castle', 'museum', 'heritage']);
const LEAST = 0.78;
/** Whether the map has a place that is called so. It takes a few milliseconds and is surer than a small model. `null`: it could not be asked. */
async function has(name: string, lang: Language, signal: AbortSignal): Promise<boolean | null> {
  if (namedAs(name)) return true;
  const dataset = datasets.get().current?.id;
  if (!dataset) return null;
  const said = [...new Set(forms(name).flatMap((f) => [f, f.replace(/^(?:озер[оа]|гор[аыу]|рек[аи]|остров|вулкан|lake|mount|mt|the|island of|city of)\s+/i, '')]))].slice(0, 5);
  try {
    const lists = await Promise.all(said.map((q) => search({ q, lang, limit: 6, dataset }, signal)));
    const plain = (s: string) => fold(s).replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
    return lists.some((l, i) => l.some((h) => h.score >= LEAST && NOTABLE.has(h.class) && (plain(h.name) === plain(said[i]!) || (CAPITAL.test(name) && h.score >= 0.84) || (plain(said[i]!).length > 5 && plain(h.name).startsWith(plain(said[i]!))))));
  } catch (e) {
    if (isAbort(e)) throw e;
    return null;
  }
}
/** `true`: all of them are on the map; `null`: nobody could tell. */
async function allThere(p: Plan, lang: Language, signal: AbortSignal): Promise<boolean | null> {
  const each = await Promise.all(p.places.map((n) => has(n, lang, signal)));
  return each.includes(false) ? false : each.includes(null) ? null : true;
}

export async function understand(text: string, lang: Language, signal: AbortSignal, last: Before | null = null): Promise<Understood> {
  const simple = readSimply(text);
  const goesOn = last && GOES_ON.test(text);
  const known = simple.plan?.places.some((p) => namedAs(p));
  /** The place is known, and what is asked about it is not. */
  const unread = !!known && ASKED.test(text) && !simple.plan!.topic && !simple.asked && simple.left.length > 0;
  // "Доллар бағамы" is not the Bahamas: a name that is only alike does not count beside words of something else.
  const alike = known && !spot(text).length && NOT_OURS.test(text);
  const idle = foreign(fold(text)) || !simple.plan?.topic && (!known || alike) && simple.asked !== 'report' && (TALK.test(text.trim()) || NOT_OURS.test(text) || (text.split(/\s+/).length < 9 && ['none', 'hello', 'thanks', 'help'].includes(senseOf(fold(text), 0) ?? '')));
  const sure = (goesOn ? null : certain(text, lang, simple.plan)) ?? (simple.sure && !unread && !simple.plan!.places.some((p) => !CAPITAL.test(p)) ? simple.plan : null);
  if (sure || (idle && !goesOn)) return { plan: idle ? null : sure, ms: null, down: null };
  // "Бурабай", "покажи чарынский каньон": the map itself knows whether there is such a place.
  const own = goesOn || unread || simple.kind || !simple.plan?.places.length || (simple.asked && simple.plan.do !== simple.asked) ? null : simple.plan;
  const there = own && (await allThere(own, lang, signal));
  if (own && there) return { plan: own, ms: null, down: null };
  const same = said.get(text);
  if (same && !goesOn) return { ...same, ms: 0 };
  const read = await askNano(text, lang, signal, simple, goesOn ? last : null, there);
  if (read.ms !== null && !goesOn) {
    if (said.size > 200) said.delete(said.keys().next().value!);
    said.set(text, read);
  }
  return read;
}
/** Only a question may have a sense that the rules have missed: in "I have dreamt of Lapland for years" a small model makes one up. */
const ASKED = /\?|(?:^|\s)(?:ли|как\S*|сколько|можно|что|где|когда|ма|ме|ба|бе|па|пе|қа[йнл]\S*|ка[йнл]\S*|неше|is|are|will|would|should|what|how|which|when|where|can|do|does|did|has|have|any)(?=[\s?!.,]|$)/i;
/** What it has made of the last requests: the same words are not asked twice. */
const said = new Map<string, Understood>();
async function askNano(text: string, lang: Language, signal: AbortSignal, simple: Read, last: Before | null, there: boolean | null): Promise<Understood> {
  const before = last ? { text: last.text.slice(0, 300), plan: { do: last.plan.do, places: last.plan.places, topic: last.plan.topic } } : null;
  /** Small words that the map does not know either are not a place. */
  const real = (p: Plan | null) => (p && (p.do === 'report' || p.topic || (p.places.length > 0 && (there === null || p.places.some((n) => CAPITAL.test(n) || namedAs(n))))) ? p : null);
  try {
    const { plan, ms } = await api<{ plan: Plan & { ask?: Ask }; ms: number }>('/assistant/plan', { method: 'POST', body: { text: text.slice(0, 300), ...(before && { before }) }, signal });
    // It did not make a plan of it. A topic or a name with a capital letter is one all the same.
    if (!isPlan(plan)) return { plan: simple.plan && (simple.plan.do === 'report' || simple.plan.topic || simple.plan.places.some((p) => CAPITAL.test(p))) ? cleaned(simple.plan) : null, ms: null, down: false };
    const places = simple.plan?.places.filter((p) => namedAs(p)) ?? [];
    if (plan.ask && !before) {
      const names = places.length ? places : plan.places;
      return { plan: { do: names.length > 1 ? 'compare' : 'fly', places: names, topic: null }, ask: plan.ask, ms, down: false };
    }
    // The names are known already, only what is wanted was not.
    if (places.length && places.length === simple.plan!.places.length && !simple.strange && !simple.asked && !before) return { plan: { do: places.length > 1 ? (places.length === 2 && ['route', 'compare'].includes(plan.do) ? plan.do : 'tour') : plan.do === 'report' ? 'report' : plan.topic ? 'show' : 'fly', places, topic: plan.do === 'route' || plan.do === 'report' ? null : plan.topic }, ms, down: false };
    const made = mend(text, plan, simple, before);
    // What it names is to be on the map, else what the words themselves say.
    if (made && made.places.length && !before && (await allThere(made, lang, signal)) === false) {
      const some = (await Promise.all(made.places.map(async (n) => ((await has(n, lang, signal)) === false ? [] : [n])))).flat();
      if (some.length) return { plan: { ...made, places: some, do: some.length > 1 ? made.do : made.do === 'report' ? 'report' : made.topic ? 'show' : 'fly' }, ms, down: false };
      const typo = made.places.length === 1 ? misspelt(made.places[0]!) : null;
      if (typo) return { plan: { ...made, places: [typo.name] }, ms, down: false };
      return { plan: made.topic ? { do: 'show', places: [], topic: made.topic } : made.places.some((n) => CAPITAL.test(n)) ? made : null, ms, down: false };
    }
    return { plan: made, ms, down: false };
  } catch (e) {
    if (isAbort(e)) throw e;
    return { plan: certain(text, lang, simple.plan) ?? cleaned(real(simple.plan)), ms: null, down: true };
  }
}
/** Of small words beside a topic none is a place that the map would know: "МКС где пролетает". */
const cleaned = (p: Plan | null): Plan | null => (p?.topic && p.places.length && !p.places.some((n) => CAPITAL.test(n)) ? { do: 'show', places: [], topic: p.topic } : p);

const LATIN: Record<string, string> = { а: 'a', ә: 'a', б: 'b', в: 'v', г: 'g', ғ: 'g', д: 'd', е: 'e', ё: 'e', ж: 'zh', з: 'z', и: 'i', і: 'i', й: 'i', к: 'k', қ: 'k', л: 'l', м: 'm', н: 'n', ң: 'n', о: 'o', ө: 'o', п: 'p', р: 'r', с: 's', т: 't', у: 'u', ұ: 'u', ү: 'u', ф: 'f', х: 'h', һ: 'h', ц: 'ts', ч: 'ch', ш: 'sh', щ: 'sh', ъ: '', ы: 'y', ь: '', э: 'e', ю: 'yu', я: 'ya' };
const latin = (s: string) => [...s.toLowerCase()].map((c) => LATIN[c] ?? c).join('').replace(/c(?!h)/g, 'k').replace(/y/g, 'i');
const lettersOf = (s: string) => latin(s).match(/[\p{L}\d]+/gu) ?? [];

/** Whether a name stands in the request, in any case, alphabet or with a slip of the finger. */
export function stands(name: string, text: string): boolean {
  const own = lettersOf(text);
  return lettersOf(name).some((n) => n.length > 2 && own.some((w) => (w.length > 2 && w.slice(0, 4) === n.slice(0, 4)) || (n.length > 4 && w.length > 4 && slip(w.slice(0, n.length), n))));
}

/** A small model may miss what stands there in plain words, and may tell of what does not. What the words say goes first. */
export function mend(text: string, said: Plan, { plan: simple, asked, kind }: Read, before: Before | null = null): Plan | null {
  // What is only meant and not named, "the capital of France", is what a model is good for.
  const told = said.places.filter((p) => !isPlain(p) && (kind || stands(p, before ? [text, before.text, ...before.plan.places].join(' ') : text)));
  const plain = (simple?.places ?? []).filter((p) => CAPITAL.test(p) || /\s[A-ZА-ЯЁӘҒҚҢӨҰҮҺІ]/.test(p));
  // Another number of them, or another name in the same letters: "Урал" for "Уральску".
  const other = plain.length !== told.length || plain.some((p, i) => /[а-я]/i.test(p) === /[а-я]/i.test(told[i]!) && !forms(p).some((f) => stands(f, told[i]!) && Math.abs(f.length - told[i]!.length) < 2));
  const places = !kind && !before && plain.length && other ? plain : told;
  if (asked === 'report') return { do: 'report', places: places.slice(0, 1), topic: null };
  const own = topicOf(text);
  // Beside a place that is named it often adds one that nobody has asked for.
  const topic = own ?? (said.places.length && !before ? null : said.topic);
  if (!places.length && !topic) return null;
  // The model has named only what does not stand there, and no word tells of a topic.
  if (!places.length && said.places.length && !own) return null;
  const several = places.length > 1;
  let action: Action = asked && several ? asked : said.do;
  if (action === 'report' || (!several && (action === 'route' || action === 'compare' || action === 'tour')) || action === 'fly' || action === 'show') action = several ? 'tour' : topic ? 'show' : 'fly';
  return { do: action, places, topic: action === 'route' ? null : topic };
}

/** A stop that needs no search. */
export interface Known {
  names: Record<Language, string>;
  at: LngLat;
  zoom: number;
  bearing: number;
  /** Of a summit, m. */
  height?: number;
}
const known = (ru: string, kk: string, en: string, lon: number, lat: number, zoom: number, bearing: number, height?: number): Known => ({ names: { ru, kk, en }, at: [lon, lat], zoom, bearing, height });
/** Summits and monuments with the side they look best from. */
export const PEAKS: readonly Known[] = [
  known('Эверест', 'Эверест', 'Everest', 86.925, 27.9881, 11.6, 20, 8849),
  known('Хан-Тенгри', 'Хан Тәңірі', 'Khan Tengri', 80.1747, 42.2108, 11.6, 160, 7010),
  known('Маттерхорн', 'Маттерхорн', 'Matterhorn', 7.6586, 45.9766, 12.4, 200, 4478),
  known('Килиманджаро', 'Килиманджаро', 'Kilimanjaro', 37.3556, -3.0674, 10.8, 30, 5895),
  known('Фудзи', 'Фудзи', 'Fuji', 138.7274, 35.3606, 11.4, 330, 3776),
];
export const WONDERS: readonly Known[] = [
  known('Пирамиды Гизы', 'Гиза пирамидалары', 'Pyramids of Giza', 31.1325, 29.9765, 15, 30),
  known('Колизей', 'Колизей', 'Colosseum', 12.4922, 41.8902, 16, 120),
  known('Петра', 'Петра', 'Petra', 35.4444, 30.3285, 14, 60),
  known('Тадж-Махал', 'Тәж-Махал', 'Taj Mahal', 78.0421, 27.1751, 16, 0),
  known('Мачу-Пикчу', 'Мачу-Пикчу', 'Machu Picchu', -72.545, -13.1631, 14.4, 320),
];
