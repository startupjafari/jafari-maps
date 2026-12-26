import type { Language, LngLat } from '@jafari/maps';
import type { NanoDict } from '../../i18n/nano';
import { api, isAbort } from '../../lib/api';
import { capitalOf } from './capitals';

export type Topic = keyof NanoDict['topics'];
export type Action = 'fly' | 'show' | 'tour' | 'compare' | 'route' | 'report';
export interface Plan {
  do: Action;
  places: string[];
  topic: Topic | null;
}
export interface Understood {
  plan: Plan | null;
  /** Milliseconds of Jafari Nano; `null`: it was not asked or did not answer, and the plan was made by the rules below. */
  ms: number | null;
  /** `null`: nobody has asked it. */
  down: boolean | null;
}

/** Word beginnings in three languages. The first that fits wins: "дожд" before "погод". */
const TOPIC_WORDS: readonly [Topic, RegExp][] = [
  ['quakes', /землетряс|сейсм|тряс[её]т|толчк|жер сілкін|зілзала|earthquake|quake|seismic|tremor/],
  ['volcanoes', /вулкан|жанартау|volcan/],
  ['fires', /пожар|горит|горят|(?<![а-яё])дым|түтін|smoke|өрт|fires?(?![a-z])|burn/],
  ['storms', /ураган|тайфун|циклон|дауыл|hurricane|typhoon|cyclone|(?<![a-z])storms?(?![a-z])/],
  ['floods', /паводк|наводнен|разлив|тасқын|flood/],
  ['satellites', /спутник|(?<![а-яё])мкс(?![а-яё])|серік|satellite|(?<![a-z])iss(?![a-z])|space station/],
  ['launches', /ракет|космодром|зымыран|rocket|launch|spaceport/],
  ['aircraft', /самол[её]т|авиа|ұшақ|aircraft|(?<![a-z])(?:air)?planes?(?![a-z])|flights/],
  ['airports', /аэропорт|әуежай|airport/],
  ['heritage', /юнеско|наследи|мұра|unesco|heritage/],
  ['glaciers', /ледник|мұздық|glacier/],
  ['power', /электростанц|(?:атомн|тепло)\S* станц|аэс|гэс|тэц|электр станция|power (?:plant|station)/],
  ['night', /ночн\S* огн|огн\S* ноч|түнгі шам|night light|city lights/],
  ['cameras', /камер|camera|webcam/],
  ['population', /насел[её]н|жител|люд\S* жив|жив[её]т люд|халық|халқ|тұрғын|народ[уа]?(?![а-яё])|population|people live|inhabitants/],
  ['air', /воздух|смог|дышат|дышит|ауа сапас|ауасы|air quality|(?<!(?:from the|by|in the) |[a-z])air(?![a-z])|smog|pollution/],
  ['rain', /дожд|осадк|ливн|ливен|жауын|жаңбыр|rain|precipitation/],
  ['snow', /снег|снеж|қар(?![а-яёәғқңөұүһі])|snow/],
  ['wind', /ветер|ветр|жел(?:і|ді)?(?![а-яёәғқңөұүһі])|wind/],
  ['clouds', /облач|облак|бұлт|cloud/],
  ['temperature', /температур|градус|(?<![a-z])degrees|жара(?![а-яё])|(?<![а-яё])жарк|(?<![а-яё])жарч|мороз|теплее|тепло(?![а-яё])|холодн|(?<![а-яё])ыстық|(?<![а-яё])суық|temperature|(?<![a-z])(?:hot|cold|warm)(?:t?er)?(?![a-z])/],
  ['weather', /погод|ауа ?райы|weather|forecast/],
];
/** Whole words of topics to recognize a slip of the finger by. */
const TOPIC_SPELLED: readonly [Topic, string][] = (
  [
    ['quakes', 'землетрясение землетрясения землетрясений earthquake earthquakes'], ['volcanoes', 'вулканы вулканов volcano volcanoes жанартаулар'], ['fires', 'пожары пожаров wildfires'],
    ['storms', 'ураганы ураганов hurricane hurricanes typhoon'], ['floods', 'наводнение наводнения паводки flooding'], ['satellites', 'спутники спутников satellites спутниктер'], ['aircraft', 'самолеты самолетов aircraft ұшақтар'],
    ['airports', 'аэропорты аэропорт airports'], ['glaciers', 'ледники ледников glaciers'], ['population', 'население населения population'], ['temperature', 'температура температуру temperature'], ['weather', 'погода погоду weather'],
  ] as const
).flatMap(([t, all]) => all.split(' ').map((w) => [t, w] as [Topic, string]));

/** One letter that is wrong, missing, too many or in the place of its neighbour; two in a long word. */
function slip(a: string, b: string): boolean {
  const most = b.length > 9 ? 2 : 1;
  if (Math.abs(a.length - b.length) > most) return false;
  let [older, row]: [number[], number[]] = [[], Array.from({ length: b.length + 1 }, (_, i) => i)];
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) {
      const same = a[i - 1] === b[j - 1];
      next[j] = Math.min(row[j]! + 1, next[j - 1]! + 1, row[j - 1]! + (same ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) next[j] = Math.min(next[j]!, older[j - 2]! + 1);
    }
    [older, row] = [row, next];
  }
  return row[b.length]! <= most;
}
const slipped = (text: string) => {
  for (const word of text.toLowerCase().match(/[\p{L}]{6,}/gu) ?? []) {
    const hit = TOPIC_SPELLED.find(([, w]) => slip(word.replace(/ё/g, 'е'), w));
    if (hit) return { topic: hit[0], word };
  }
  return null;
};

export const topicOf = (text: string): Topic | null => TOPIC_WORDS.find(([, r]) => r.test(text.toLowerCase()))?.[0] ?? slipped(text)?.topic ?? null;

const ACTION_WORDS: readonly [Action, RegExp][] = [
  ['report', /отч[её]т|справк[уа]|(?<![а-яё])документ|pdf|есеп|report(?!er)/],
  ['compare', /сравн|отлича|разниц|салыстыр|айырма|compar|(?<![a-z])(?:vs|versus)(?![a-z])|differ|(?<![а-яё])против(?![а-яё])|[а-яё]ее чем(?![а-яё])|(?<=er )than(?![a-z])|қарағанда|(?<![а-яё])что (?:больше|меньше|выше)|(?:где|какой город|какая страна) (?:тепл|холодн|жарч|больше|выше)|which (?:one )?is|қайсысы/],
  ['route', /маршрут|(?<![а-яё])(?:до|про|по|при)?ехать|добраться|(?<![а-яё])дорог[аиу]|(?<![а-яё])путь|на машине|на авто|(?<![а-яё])жол(?:ы|ын)?(?![а-яёәғқңөұүһі])|көлікпен|бару|road trip|барамын|жетемін|route|directions?|(?<![a-z])drive|driving|by (?:car|road)|get from|how far/],
  ['tour', /экскурси|(?<![а-яё])(?:тур|тура|туром|облети|облет|провези|прокати)(?![а-яё])|путешеств|саяхат|аралат|аралап|(?<![a-z])(?:tour|trip|journey)(?![a-z])/],
];
/** Words that are not a part of a name. */
const FILLER = new RegExp(
  `^(?:${[
    'слушай|слушайте|смотри|скажи|скажите|эй|покажи|показать|покажите|покажешь|лети|летим|летите|слетай|слетаем|полетели|полететь|полетим|полет[аы]?|перелет|открой|откройте|найди|найти|где|куда|откуда|сейчас|теперь|сегодня|какие|какой|какая|какое|есть|сделай|сделайте|составь|подготовь|построй|проложи|создай|нужен|нужна|нужно|надо|хочу|хочется|хотел|хотела|хотелось|бы|посмотреть|посмотрим|посмотри|увидеть|глян(?:ем|уть|ь|ьте)|взглянуть|как|мне|меня|нас|нам|мы|я|что|чем|чего|там|тут|здесь|и|а|ну|же|ли|или|но|то|в|во|на|по|из|от|до|к|ко|над|под|про|с|со|о|об|обо|у|за|для|при|это|этому|этом|этой|эту|этот|этим|месту|место|месте|места|мир|мира|мире|миру|весь|всем|всей|все|всё|всех|давай|давайте|можешь|можете|можно|могу|пожалуйста|плиз|пжлст|пжл|поехали|поедем|поехать|едем|махн[её]м|отправимся|отвези|перенеси|перемести|приблизь|находится|находятся|расположен|расположена|идет|идёт|лежит|был|была|будет|бывает|происходит|происходят|запускают|извергаются|извергается|действующие|активные|больше|меньше|выше|сколько|карта|карту|карте|картах|лес|леса|сначала|потом|затем|после|между|городам|города|город|городе|страна|страну|стране|ещё|еще|снова|очень|сильно|сильный|последние|последних|объекты|атомные|тепловые|высоты|свысока|ехать|времени|далеко',
    'тыңда|айтшы|көрсет|көрсетші|көрсетіңіз|көрсетіңізші|ұш|ұшайық|ұшып|барайық|барайын|апар|апаршы|қайда|қайдан|қазір|бүгін|қай|қандай|қалай|қанша|қаншалықты|бар|ма|ме|ба|бе|па|пе|жерде|жерге|жерден|жер|жаса|жасап|жасашы|бер|берші|маған|бізге|мен|бен|пен|және|осы|бұл|сол|туралы|бойынша|дейін|үстінде|үстіндегі|көргім|көру|келеді|барғым|керек|картаны|картада|әлем|әлемде|әлемдегі|атқылап|жатқан|жатыр|жатырған|тұр|тұрады|жауып|болып|соғып|ашшы|аш|тап|табыңыз|өтінемін|алдымен|содан|кейін|одан|ұшыру|ұшырулар|ұшырылады|адам|ал',
    "hey|listen|say|tell|visit|show|me|us|fly|flying|take|bring|go|going|let|let's|lets|to|find|open|where|where's|is|it's|are|it|its|there|here|now|right|today|currently|in|into|of|the|on|over|above|at|from|for|and|or|a|an|any|about|make|create|prepare|give|need|want|wanna|i|i'd|i'm|i'll|we|you|would|could|can|like|love|please|pls|this|that|place|places|city|country|world|all|what|what's|whats|how|how's|do|does|did|get|see|look|zoom|big|bigger|smaller|between|with|than|first|then|next|after|finally|by|much|many|happening|erupting|active|upcoming|latest|recent|strong|sites?|cover|map|up|some|raining|snowing|there's|which|forest|nuclear",
  ].join('|')})$`,
);
/** A kind of places to be named one by one, or a place that is meant and not named: these are for the model. */
const KIND = /столиц|астанас|астанала|capital|(?<![а-яё])сам(?:ый|ая|ое|ые|ых|ым)(?![а-яё])|(?<![а-яёәғқңөұүһі])ең(?![а-яёәғқңөұүһі])|(?<![a-z])(?:highest|biggest|largest|longest|deepest|famous|great|greatest|best|tallest|most)(?![a-z])|велик|известн|знаменит|крупнейш|главн|ұлы|үлкен|әйгілі|чудес|кереме|wonder|город(?:а|ам|ов|ами)(?![а-яё])|қалалар|cities|вершин|шыңдар|peaks|summits|mountains|стран(?:ы|ам)(?![а-яё])|елдер|countries|родин/i;
/** What is said of a name and written small beside it. */
const GENERIC = /^(?:озер[оауе]|гор[аыуе]|рек[аиуе]|остров\S*|пустын\S+|море|моря|вулкан|водопад\S*|каньон\S*|полуостров\S*|пролив\S*|залив\S*|теңізі\S*|шыңы\S*|көлі\S*|тауы\S*|тауларын\S*|өзені\S*|шөлі\S*|аралы\S*|lake|mount|river|island|sea|desert|bay|gulf|falls|океан\S*|мұхит\S*|ocean)$/i;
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
}

/** Simple requests without a model. Names stay in the case they were written in: the search finds most of them. */
export function readSimply(text: string): Read {
  const low = text.toLowerCase();
  const topic = topicOf(low);
  const kind = KIND.test(text);
  const slipOf = TOPIC_WORDS.some(([, r]) => r.test(low)) ? null : slipped(text)?.word;
  let asked = ACTION_WORDS.find(([, r]) => r.test(low))?.[0];
  // What names a topic or an action is not a part of a name, also when it is two words: it parts them.
  let rest = text.replace(PAIRS, (m) => m.replaceAll(' ', JOINT));
  if (slipOf) rest = rest.replace(new RegExp(slipOf, 'i'), ' ');
  rest = [...TOPIC_WORDS, ...ACTION_WORDS].reduce((s, [, r]) => s.replace(new RegExp(`[${LOWER}-]*(?:${r.source})[${LOWER}]*`, 'gi'), ' ; '), rest);
  // "Лондон ба, Париж бе?"
  if (/\s(?:ба|бе|ма|ме|па|пе)\s*,.*\s(?:ба|бе|ма|ме|па|пе)(?:\s|[?!.]|$)/i.test(text)) asked ??= 'compare';
  // "Астанадан Алматыға": the way begins with the word that ends so.
  const kazakh = !/(?:^|\s)(?:из|от|from)\s/i.test(text);
  if ((asked === 'route' || !asked) && kazakh) rest = rest.replace(new RegExp(`([${UPPER}][${LOWER}]*[дтн][ае]н)\\s+(?=[${UPPER}])`), '$1, ');
  const several = asked === 'compare' || asked === 'route' || asked === 'tour' || /(?:^|\s)(?:из|от)\s.+\s(?:в|во|до|на)\s|(?:^|\s)from\s.+\sto\s/i.test(text);
  let strange = false;
  let small = false;
  const named: { name: string; at: number }[] = [];
  const add = (words: string[]) => {
    const name = words.join(' ').replaceAll(JOINT, ' ');
    if (name.length > 1) named.push({ name, at: text.indexOf(name) });
  };
  for (const part of rest.split(several ? ENDS : PARTS)) {
    const list = part.replace(/[?!.«»"“”()]/g, ' ').split(/\s+/).filter(Boolean);
    const known = (w: string) => FILLER.test(w.toLowerCase()) || (KIND.test(w) && !GENERIC.test(w));
    // The first word of a sentence is written with a capital letter too.
    const names = list.map((w) => CAPITAL.test(w) && !known(w));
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
          if (!known(w)) strange = true;
        }
      }
      if (list.some((w, i) => (i < from || i > to) && !known(w))) strange = true;
    } else {
      kept = list.filter((w) => !known(w));
      if (kept.length) small = true;
    }
    add(kept);
  }
  // Small words beside names that stand out are words, not names.
  let list = named.some((n) => CAPITAL.test(n.name)) ? named.filter((n) => /[A-ZА-ЯЁӘҒҚҢӨҰҮҺІ]/.test(n.name)) : named;
  if (list.length < named.length) strange = true;
  // "В Алматы из Астаны".
  if (list.length === 2 && several && list[1]!.at > 0 && /(?:^|\s)(?:из|от|from)\s+$/i.test(text.slice(0, list[1]!.at)) && !/(?:^|\s)(?:из|от|from)\s+$/i.test(text.slice(0, list[0]!.at)) && asked !== 'compare') list = [list[1]!, list[0]!];
  const places = list.map((n) => n.name).slice(0, 6);
  if (!asked && places.length === 2) {
    if (/(?:^|\s)(?:или|or|әлде|немесе)\s/i.test(text)) asked = 'compare';
    else if (several && !topic) asked = 'route';
  }
  const action: Action = asked && (asked === 'report' || places.length > 1) ? asked : places.length > 1 ? 'tour' : topic ? 'show' : 'fly';
  const plan: Plan | null = places.length || (action === 'show' && topic) || action === 'report' ? { do: action, places, topic: action === 'report' || action === 'route' ? null : topic } : null;
  // An action that has fewer ends than it needs was not read to its end.
  const whole = !asked || asked === 'report' || places.length > 1;
  return { plan, asked, strange: strange || small, kind, sure: !!plan && !strange && !small && !kind && whole && !(asked === 'route' && places.length > 2) };
}
export const guess = (text: string): Plan | null => readSimply(text).plan;

/** Words to a person and not to a map. */
const TALK = /^(?:привет|здравствуй|добр(?:ый|ое|ой) (?:день|утро|вечер)|пока(?!ж)|спасибо|благодар|кто ты|ты кто|как дела|как тебя|расскажи (?:анекдот|сказк|шутк|стих)|напиши|сочини|переведи|реши|подскажи рецепт|рецепт|сәлем|салем|рақмет|рахмет|қалайсың|қайырлы|сен кім|жаз(?:ып)?\s|hello|hi(?![a-z])|hey(?![a-z])|thank|good (?:morning|evening|afternoon|night)|who are you|how are you|tell me a (?:joke|story)|write|translate|solve|bye)/i;

/** What needs no model at all: a small one tells some of it wrongly although it is well known. */
function certain(text: string, lang: Language, simple: Plan | null): Plan | null {
  const land = simple?.do === 'fly' && simple.places.length === 1 ? simple.places[0]! : null;
  if (land && /столиц[аыуе](?![а-яё])|астанасы|(?<![a-z])capital(?![a-z])/i.test(text)) {
    const city = capitalOf(forms(land), lang);
    if (city) return { do: 'fly', places: [city], topic: null };
  }
  if (!simple?.places.some((p) => CAPITAL.test(p)) && /сам\S* высок\S* (?:гор[ауы]|вершин[ауы])(?![а-яё])|highest (?:mountain|peak|summit)(?!s)|ең биік (?:шың|тау)(?!дар|лар)/i.test(text)) return { do: 'fly', places: [PEAKS[0]!.names[lang]], topic: null };
  if (!/столиц|астаналар|capitals/i.test(text) || !/центральн\S* ази|средн\S* ази|орта\S* азия|central asia/i.test(text)) return null;
  const names: Record<Language, string[]> = { ru: ['Астана', 'Бишкек', 'Ташкент', 'Душанбе', 'Ашхабад'], kk: ['Астана', 'Бішкек', 'Ташкент', 'Душанбе', 'Ашхабад'], en: ['Astana', 'Bishkek', 'Tashkent', 'Dushanbe', 'Ashgabat'] };
  return { do: 'tour', places: names[lang], topic: null };
}

const isPlan = (v: unknown): v is Plan => !!v && typeof v === 'object' && Array.isArray((v as Plan).places) && typeof (v as Plan).do === 'string';

/** The last request, for what goes on from it. */
export interface Before {
  text: string;
  plan: Plan;
}
/** Long words about the last request; the short ones are read without a model (dialogue.ts). Others are not told of it: it would mix into them. */
const GOES_ON = /(?:^|\s)(?:то же|та же|тот же|те же|такое же|такой же|такую же|вместо|оттуда|там|туда|его|её|ее|их|этого|этой|этом|а если|кроме|без|убери|same|instead|there|them|it|that|those|without|drop|remove|except|орнына|сонда|сондай|онда|одан|содан|оны|оларды|дәл солай|тура сондай)(?=[\s,.?!]|$)/i;

export async function understand(text: string, lang: Language, signal: AbortSignal, last: Before | null = null): Promise<Understood> {
  const simple = readSimply(text);
  const idle = TALK.test(text.trim()) && !simple.plan?.topic;
  const sure = (last && GOES_ON.test(text) ? null : certain(text, lang, simple.plan)) ?? (simple.sure ? simple.plan : null);
  if (sure || idle) return { plan: idle ? null : sure, ms: null, down: null };
  const before = last && GOES_ON.test(text) ? { text: last.text.slice(0, 300), plan: { do: last.plan.do, places: last.plan.places, topic: last.plan.topic } } : null;
  try {
    const { plan, ms } = await api<{ plan: unknown; ms: number }>('/assistant/plan', { method: 'POST', body: { text: text.slice(0, 300), ...(before && { before }) }, signal });
    if (isPlan(plan)) return { plan: mend(text, plan, simple, before), ms, down: false };
    // It did not make a plan of it. A topic or a name with a capital letter is one all the same.
    const own = simple.plan;
    return { plan: own && (own.do === 'report' || own.topic || own.places.some((p) => CAPITAL.test(p))) ? own : null, ms: null, down: false };
  } catch (e) {
    if (isAbort(e)) throw e;
    return { plan: certain(text, lang, simple.plan) ?? simple.plan, ms: null, down: true };
  }
}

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
  const told = said.places.filter((p) => kind || stands(p, before ? [text, before.text, ...before.plan.places].join(' ') : text));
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
