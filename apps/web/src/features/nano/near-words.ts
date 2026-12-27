import type { Language } from '@jafari/maps';
import { kindOf, NEAR, type NearId, together } from './near-kinds';
import { fold } from './names';
import { guess, seen, topicOf } from './plan';
import { foreign } from './sense';
import { plainTopic } from './topics';

/** Where it is looked for. */
export type NearWhere =
  /** What is shown, otherwise where the user is, otherwise the middle of the map. */
  | { in: 'here' }
  /** Words about the user: the position is asked for. */
  | { in: 'me' }
  /** The district or the town that is shown. */
  | { in: 'district' | 'town' }
  | { in: 'view' }
  | { in: 'drawn' }
  /** `around`: near it and not in it. */
  | { in: 'place'; name: string; around: boolean };
export type Trait = 'island' | 'mountains' | 'forest' | 'town' | 'high' | 'big' | 'small';
export type Lack = 'wifi' | 'wheelchair' | 'terrace' | 'price' | 'rating' | 'children' | 'pets' | 'cards' | 'quiet';
export type NearAsk =
  | {
      is: 'find';
      /** `null`: only by its name. */
      kind: NearId | null;
      where: NearWhere;
      /** "Open now", "open round the clock". */
      open: 'now' | 'always' | null;
      beside: { kind: NearId; inside: boolean } | null;
      cuisine: string | null;
      /** What was asked and what the map does not tell of. */
      lacks: Lack[];
      /** A word of its name or, when nothing is called so, a place. */
      q: string | null;
      /** One is asked for, and not all of them. */
      one: boolean;
    }
  | { is: 'round'; where: NearWhere }
  | { is: 'count'; kind: NearId; where: NearWhere }
  | { is: 'way'; kinds: NearId[]; from: string | null; to: string | null }
  | { is: 'like'; kind: NearId; traits: Trait[]; where: NearWhere }
  | { is: 'this' };

const L = '(?<![\\p{L}\\p{N}])';
const R = '(?![\\p{L}\\p{N}_])';
const any = (s: string, flags = 'iu') => new RegExp(`${L}(?:${s})${R}`, flags);
const w = '\\p{L}*';

const ME = any(
  `(?:рядом|недалеко|неподал[её]ку|вокруг|около|возле|поблизости|ближайш${w}|ближе\\s+всего)\\s+(?:со?|от|ко?)?\\s*(?:мной|мною|меня|мне)|(?:у|возле|около|от)\\s+моей\\s+геопозици${w}|где\\s+я(?:\\s+(?:сейчас|нахожусь))*|от\\s+меня|менің\\s+(?:жан${w}|маңай${w}|қас${w}|айналам${w})|маған\\s+(?:ең\\s+)?жақын${w}|(?:near(?:est|by)?|around|close(?:st)?|next)\\s+(?:to\\s+)?me|(?:near|around)\\s+my\\s+(?:location|position)|where\\s+i\\s+am`,
);
const DRAWN = any(
  `(?:в|внутри|по)\\s+(?:этой\\s+|моей\\s+)?(?:выделенн${w}|нарисованн${w}|обвед[её]нн${w}|очерченн${w}|отмеченн${w})\\s*(?:област${w}|зон${w}|участк${w}|контур${w}|мест${w}|территори${w}|фигур${w})?|(?:в|внутри)\\s+(?:этой\\s+)?(?:области|контура|контуре|фигуры|фигуре|полигона|полигоне|рамке|рамки)(?:\\s*,?\\s*котор${w}\\s+я\\s+(?:нарисовал|выделил|обв[её]л)${w})?|(?:сызылған|белгіленген|таңдалған|салынған|мен\\s+сызған)\\s+(?:аумақ|аймақ|жер|контур|аудан)${w}|(?:in|inside|within)\\s+(?:the\\s+|this\\s+|my\\s+)?(?:drawn\\s+|selected\\s+|marked\\s+|outlined\\s+)(?:area|shape|region|zone|polygon)|(?:in|inside|within)\\s+(?:the\\s+|this\\s+|my\\s+)?(?:shape|polygon|outline)|(?:in|inside)\\s+the\\s+area\\s+i\\s+(?:drew|selected|marked)`,
);
const DISTRICT = any(`(?:в|по|на)\\s+(?:этом|данном|моём|моем|нашем)\\s+(?:районе|микрорайоне)|(?:осы|бұл|менің|біздің)\\s+(?:ауданда${w}|ауданның|шағынауданда${w})|in\\s+(?:this|my|our)\\s+(?:district|neighbou?rhood|area)`);
const TOWN = any(`(?:в|по)\\s+(?:этом|данном|моём|моем|нашем)\\s+(?:городе|селе|пос[её]лке|ауле)|в\\s+городе|(?:осы|бұл|менің|біздің)\\s+(?:қалада${w}|ауылда${w})|қалада|in\\s+(?:this|my|our|the)\\s+(?:city|town|village)`);
const VIEW = any(`на\\s+(?:экране|карте)|(?:в|на)\\s+видимой\\s+(?:области|части)|экранда(?:ғы)?|картада(?:ғы)?|on\\s+(?:the\\s+|my\\s+)?(?:screen|map)|in\\s+(?:the\\s+)?view`);
const NEAREST = `(?:сам${w}\\s+)?ближайш${w}|(?:по)?ближе(?:\\s+всего)?|(?:ең\\s+)?жақын(?:дағы|ы|ырақ)?|(?:the\\s+)?(?:nearest|closest)`;
const HERE = any(
  `(?:ең\\s+)?(?:жақын\\s+)?(?:маңай|маң)(?:да|дағы|ында|ындағы)|${NEAREST}|рядом|недалеко|неподал[её]ку|поблизости|вблизи|вокруг|по\\s+соседству|в\\s+шаговой\\s+доступности|(?:где-?\\s?)?(?:здесь|тут)|(?:в|на)\\s+(?:этом|данном)\\s+месте|айнала(?:да|дағы)|осында|осы\\s+(?:жерде|маңда|маңайда)(?:гі|ғы)?|мұнда|near(?:by)?|around(?:\\s+here)?|close\\s+by|(?:over\\s+)?here|(?:in|within)\\s+walking\\s+distance`,
);
const ONE = any(NEAREST);
const ALWAYS = any(`круглосуточн${w}|24\\s*(?:/|на)\\s*7|24\\s+часа|круглые\\s+сутки|ночн(?:ая|ой|ые|ую|ое)|тәулік\\s+бойы(?:\\s+(?:жұмыс\\s+істей${w}|ашық))?|(?:open\\s+)?(?:24\\s+hours|round\\s+the\\s+clock|all\\s+night|24-hour)`);
const OPEN = any(`открыт(?:о|а|ы|ая|ые|ый|ую)|работа(?:ет|ют|ющ${w})|ашық(?:\\s+тұрған)?|жұмыс\\s+істеп\\s+(?:тұрған|жатқан|тұр)|істеп\\s+тұр${w}|(?:is\\s+|are\\s+)?(?:still\\s+)?open`);
const NOW = any(`(?:прямо\\s+)?сейчас|ещ[её]|уже|сегодня|в\\s+это\\s+время|қазір(?:гі)?|бүгін|осы\\s+уақытта|(?:right\\s+)?now|today|at\\s+this\\s+hour|still|currently`);
const COUNT = any(`(?:сколько|количество|число|посчитай|сосчитай)(?:\\s+(?:всего|есть|тут|здесь))?|қанша|неше|how\\s+many|(?:the\\s+)?number\\s+of|count(?:\\s+the)?`);
const WAY = any(`по\\s+(?:пути|дороге|маршруту|трассе|ходу)|вдоль(?:\\s+(?:дороги|маршрута|пути|трассы))?|на\\s+(?:маршруте|трассе|пути)|жол(?:да|дағы|ы?\\s+бойы(?:нда|ндағы|мен)?|\\s*үсті(?:нде)?)|маршрут\\s+бойы${w}|(?:on|along)\\s+(?:the\\s+|my\\s+|this\\s+)?(?:way|route|road|trip)|en\\s+route`);
const ROUTE = any(`маршрут${w}|дорог${w}|пут[ьи]|проложи${w}|поездк${w}|еду|едем|ехать|доехать|проехать|жол(?:ды|ы)?|сапар${w}|жүр${w}|route|drive|driving|(?:road\\s*)?trip|directions?`);
const WITH_STOPS = any(`с\\s+остановк${w}(?:\\s+на)?|чтобы\\s+(?:были?|заехать)|with\\s+stops?(?:\\s+(?:at|for))?|stops?\\s+(?:at|for)|с|со|with|бар|арқылы`);
const SHOW = any(`(?:а\\s+)?(?:где|куда|покажи(?:те)?|найди(?:те)?|найти|подскажи(?:те)?|посоветуй(?:те)?|ищу|нужн(?:а|о|ы|ен)|есть\\s+ли|есть|хочу|можно|какие|какая|какой|отметь|выведи|отобрази)|қайда|қайдан|көрсет${w}|тап(?:\\s+(?:бер${w}|шы))?|тауып\\s+бер${w}|керек|бар\\s+ма|қандай|where(?:\\s+(?:is|are|can))?|show(?:\\s+me)?|find(?:\\s+me)?|look\\s+for|is\\s+there|are\\s+there|any|need|which|what`);
const FILLER = any(
  [
    'а|и|ну|же|ли|бы|вот|мне|нам|я|мы|можно|нужно|надо|хочу|пожалуйста|плиз|слушай|скажи|скажите|наш|всего|все|всех|весь|какие|какая|какой|какое|какие-нибудь|какая-нибудь|какой-нибудь|какое-нибудь|нибудь|какой-то|какая-то|есть|находится|находятся|расположена?|расположены|имеется|имеются|сюда|отсюда|туда|самая?|самое|самый|это|этот|эта|эти|быстро|быстрее|пешком|дойти|дойду|доехать|добраться|сходить|пойти|зайти|заехать|остановиться|купить|вкусно|вкусную?|хорошо|хорошая|хороший|хорошее|хорошие|место|места|мест|местечко|точки|точка|список|через|чтобы|что|который|которая|которое|которые|где-нибудь|где-то|любая|любой|любое|какую-нибудь|посидеть|выпить|попить|штук',
    'маған|бізге|мен|біз|болса|болады|бола|ма|ме|ба|бе|па|пе|мынау|осы|сол|бар|барлық|барлығы|ең|қандай|қайсы|керек|өтінемін|өтініш|айт|айтшы|айтыңызшы|көрсетші|көрсетіңіз|тапшы|тауып|бер|берші|беріңіз|жерде|жер|орын|орындар|бару|баруға|болатын|екен|жаяу|дейін|дана|және|де|да|та|те|не|нелер',
    'please|the|a|an|some|any|to|for|of|is|are|there|can|could|i|we|you|do|does|me|us|my|get|go|have|has|good|nice|great|place|places|spot|spots|list|all|it|its|that|which|with|and|or|on|in|at|from|by|walk|want|would|like|need|buy|one|ones|somewhere|anywhere|located|total|exist|along',
  ].join('|'),
  'giu',
);

/** The middle of a town. */
const CENTRE = any(`(?:в\\s+)?(?:сам${w}\\s+)?центр(?:е|а|у|ом)?(?:\\s+город${w})?|в\\s+центральн${w}\\s+(?:част|район)${w}|(?:дәл\\s+)?(?:қала${w}\\s+)?(?:орталығ${w}|ортасы${w})|(?:in|near)\\s+(?:the\\s+)?(?:very\\s+)?(?:cent(?:re|er)|heart|middle)(?:\\s+of(?:\\s+(?:the\\s+)?(?:city|town))?)?|(?:(?:in|near)\\s+)?(?:the\\s+)?(?:city|town)\\s+cent(?:re|er)(?:\\s+of)?|(?:in\\s+)?(?:downtown|central(?=\\s+(?:part|area|district)))`);
/** How much it matters. */
const RATHER = any(`лучше(?:\\s+(?:бы|всего))?|желательно|предпочтительно|по\\s+возможности|если\\s+можно|жақсырақ|дұрысы|мүмкін\\s+болса|қаласа${w}|preferably|ideally|if\\s+possible|better|altogether|overall|in\\s+total|in\\s+all|общей\\s+сложности|жалпы|барлығы`);

const LACKS: readonly [Lack, RegExp][] = [
  ['wifi', any(`(?:с\\s+)?(?:бесплатн${w}\\s+)?(?:wi-?\\s?fi|вай-?\\s?фа${w}|вайфа${w}|интернет${w})(?:\\s+бар)?|with\\s+(?:free\\s+)?(?:wi-?\\s?fi|internet)`, 'giu')],
  ['wheelchair', any(`(?:с\\s+)?(?:пандус${w}|доступн${w}\\s+для\\s+(?:колясок|инвалид${w})|для\\s+(?:инвалид${w}|колясочник${w})|безбарьерн${w})|мүгедек${w}(?:\\s+арба${w})?(?:\\s+(?:үшін|арналған))?|(?:with\\s+)?(?:wheelchair${w}(?:[\\s-]+(?:access\\p{L}*|friendly))?|step-free)`, 'giu')],
  ['terrace', any(`с\\s+(?:летн${w}\\s+)?(?:террас${w}|веранд${w})|(?:жазғы\\s+)?(?:терраса|веранда)сы?\\s+бар|with\\s+(?:a\\s+)?(?:terrace|patio|outdoor\\s+seating)`, 'giu')],
  ['price', any(`недорог${w}|деш[её]в${w}|бюджетн${w}|арзан${w}|cheap(?:est)?|inexpensive|budget|affordable`, 'giu')],
  ['rating', any(`(?:сам${w}\\s+)?лучш(?:ий|ая|ее|ие|их|ую)|с\\s+(?:хорош${w}|высок${w})\\s+(?:рейтинг|отзыв)${w}|с\\s+отзыв${w}|(?:ең\\s+)?жақсы|best|top(?:-rated)?|(?:well|highly)[\\s-]rated|with\\s+good\\s+reviews`, 'giu')],
  ['children', any(`с\\s+детск${w}\\s+(?:комнат|зон|уголк)${w}|балалар\\s+(?:бөлме|аймағы)${w}(?:\\s+бар)?|(?:with\\s+a\\s+)?(?:kids|children)\\s+(?:room|area)|(?:kid|child|family)[\\s-]friendly`, 'giu')],
  ['pets', any(`(?:можно\\s+)?с\\s+(?:собак${w}|животн${w})|(?:pet|dog)[\\s-]friendly`, 'giu')],
  ['cards', any(`(?:с\\s+)?оплат${w}\\s+карт${w}|(?:takes?|accepts?)\\s+cards?`, 'giu')],
  ['quiet', any(`тих(?:ое|ий|ая|ую)|спокойн${w}|уютн${w}|тыныш|жайлы|quiet|cos[yi]`, 'giu')],
];
/** Words of a request, and how OpenStreetMap writes it. */
export const CUISINES: Record<string, { words: string; osm: RegExp; name: Record<Language, string> }> = {
  pizza: { words: `пицц${w}|pizzas?|pizzerias?`, osm: /pizza/, name: { ru: 'пицца', kk: 'пицца', en: 'pizza' } },
  sushi: { words: `суши|роллы|японск${w}|жапон(?:\\s+(?:тағам|ас)${w})|sushi|japanese|ramen|рамен`, osm: /sushi|japanese|ramen/, name: { ru: 'японская кухня', kk: 'жапон асханасы', en: 'Japanese' } },
  italian: { words: `итальянск${w}|италиялық|italian|паста|pasta`, osm: /italian|pasta/, name: { ru: 'итальянская кухня', kk: 'итальян асханасы', en: 'Italian' } },
  korean: { words: `корейск${w}|кәріс|корей|korean`, osm: /korean/, name: { ru: 'корейская кухня', kk: 'корей асханасы', en: 'Korean' } },
  chinese: { words: `китайск${w}|қытай(?=\\s+(?:асхана|тағам|мейрамхана))|chinese`, osm: /chinese/, name: { ru: 'китайская кухня', kk: 'қытай асханасы', en: 'Chinese' } },
  georgian: { words: `грузинск${w}|хинкал${w}|хачапури|грузин(?=\\s+(?:асхана|тағам|мейрамхана))|georgian`, osm: /georgian/, name: { ru: 'грузинская кухня', kk: 'грузин асханасы', en: 'Georgian' } },
  uzbek: { words: `узбекск${w}|плов|өзбек(?=\\s+(?:асхана|тағам|мейрамхана))|палау|uzbek|plov`, osm: /uzbek/, name: { ru: 'узбекская кухня', kk: 'өзбек асханасы', en: 'Uzbek' } },
  kazakh: { words: `казахск${w}|бешбармак|қазақ(?=\\s+(?:асхана|тағам|мейрамхана))|kazakh`, osm: /kazakh/, name: { ru: 'казахская кухня', kk: 'қазақ асханасы', en: 'Kazakh' } },
  turkish: { words: `турецк${w}|түрік(?=\\s+(?:асхана|тағам|мейрамхана))|донер${w}|дөнер|шаурм${w}|шаверм${w}|turkish|d[oö]ner|shawarma|kebabs?`, osm: /turkish|kebab|doner|shawarma/, name: { ru: 'турецкая кухня, донер', kk: 'түрік асханасы, дөнер', en: 'Turkish, kebab' } },
  indian: { words: `индийск${w}|үнді(?=\\s+(?:асхана|тағам|мейрамхана))|indian`, osm: /indian/, name: { ru: 'индийская кухня', kk: 'үнді асханасы', en: 'Indian' } },
  burger: { words: `бургер${w}|гамбургер${w}|burgers?`, osm: /burger/, name: { ru: 'бургеры', kk: 'бургер', en: 'burgers' } },
  grill: { words: `шашлык${w}|кәуап${w}|гриль|barbecue|bbq|shashlik|grill`, osm: /barbecue|shashlik|grill|kebab|steak/, name: { ru: 'шашлык, гриль', kk: 'кәуап, гриль', en: 'barbecue, grill' } },
  vegan: { words: `веган${w}|вегетариан${w}|vegan|vegetarian`, osm: /vegan|vegetarian/, name: { ru: 'вегетарианская кухня', kk: 'вегетариан асханасы', en: 'vegetarian' } },
};

const TRAITS: readonly [Trait, RegExp][] = [
  ['island', any(`с\\s+остров${w}|остров${w}\\s+(?:посередине|внутри|посреди)|арал${w}\\s+бар|(?:with|that\\s+has|has)\\s+(?:an?\\s+)?islands?|islands?\\s+in\\s+(?:it|the\\s+middle)`, 'giu')],
  ['high', any(`высокогорн${w}|высоко\\s+в\\s+горах|(?:ең\\s+)?биік\\s*(?:таудағы)?|high(?:est)?(?:\\s+in\\s+the\\s+mountains)?`, 'giu')],
  ['mountains', any(`(?:у|в|среди|возле|около|рядом\\s+с|под|между)\\s+гор(?:ах|ами|ы|е|ой)?|горн${w}|таулы|тау(?:лар)?(?:дағы|\\s+(?:етегінде|арасында|жанында)\\p{L}*)|(?:in|by|near|among|under)\\s+(?:the\\s+)?mountains?|mountain|alpine`, 'giu')],
  ['forest', any(`в\\s+лесу|среди\\s+леса|у\\s+леса|лесн(?:ое|ые|ой|ая)|орман(?:дағы|\\s+(?:ішінде|жанында|арасында)\\p{L}*)|in\\s+(?:the\\s+|a\\s+)?(?:forest|woods)|by\\s+(?:the\\s+|a\\s+)?forest`, 'giu')],
  ['town', any(`(?:у|возле|около|рядом\\s+с|недалеко\\s+от|близко\\s+к)\\s+город(?:а|ом|у)|қала\\s+(?:жанында|маңында)\\p{L}*|(?:near|close\\s+to|by)\\s+(?:a|the)\\s+(?:town|city)`, 'giu')],
  ['big', any(`(?:сам${w}\\s+)?(?:больш(?:ое|ие|ая|ой|ую|их)|крупн${w}|огромн${w})|(?:ең\\s+)?(?:үлкен|ірі)|(?:the\\s+)?(?:largest|biggest|big|large|huge)`, 'giu')],
  ['small', any(`(?:сам${w}\\s+)?(?:маленьк${w}|небольш${w})|кішкентай|шағын|small|little|tiny`, 'giu')],
];
const NATURE: ReadonlySet<NearId> = new Set(['lake', 'reservoir']);
/** Mostly parts of names, and a visit to them is rarely meant: only when something near is asked for. */
const LAND_ONLY: ReadonlySet<NearId> = new Set(['lake', 'river', 'forest', 'reservoir', 'reserve', 'airport', 'metro', 'park', 'waterfall', 'beach', 'market']);

const THIS = /^(?:(?:а|ну|скажи|подскажи)\s+)?что\s+(?:это|тут|здесь)(?:\s+(?:такое|за\s+(?:место|здание|объект|дом|штука|точка|постройка|озеро|гора|река)|на\s+карте))?$|^что\s+за\s+(?:здание|место|дом|объект)(?:\s+(?:это|здесь|тут))?$|^что\s+(?:находится\s+)?в\s+этой\s+точке$|^(?:бұл|мынау)\s+(?:не(?:\s+нәрсе)?|қандай\s+(?:жер|ғимарат|нысан|орын))$|^what(?:['’]?s|\s+is)\s+(?:this|that)(?:\s+(?:place|building|thing|object|spot))?(?:\s+on\s+the\s+map)?$/iu;
const ROUND = new RegExp(
  `^(?:(?:а|ну)\\s+)?(?:покажи\\s+|скажи\\s+|расскажи\\s+)?(?:что|чего|какие\\s+места)\\s+(?:интересного\\s+|есть\\s+|находится\\s+|полезного\\s+)*(?:рядом|вокруг|поблизости|неподал[её]ку|по\\s+соседству|около|возле|недалеко)|^(?:маңайда|айналада|жақын\\s+жерде|жақын\\s+маңда|осы\\s+маңда|осы\\s+жерде|менің\\s+(?:маңайымда|айналамда|жанымда))\\s+не(?:лер)?\\s+бар|(?:жанында|маңында|айналасында)\\s+не(?:лер)?\\s+бар$|^what(?:['’]?s|\\s+is)?\\s+(?:there\\s+)?(?:interesting\\s+)?(?:nearby|around|near|close\\s+(?:by|to))`,
  'iu',
);

interface Named {
  id: NearId;
  start: number;
  end: number;
}
/** Every kind that is named, in the order it stands. */
function kindsIn(s: string): Named[] {
  const out: Named[] = [];
  const kazakh = /[әғқңөұүһі]|маңайда|айналада|(?<!\p{L})(?:неше|мектеп|емхана|дукен|маган|керек)|^(?!.*(?<!\p{L})(?:где|куда|какой|в|во|на)(?!\p{L})).*\p{L}{3}[дт][ае](?:г[ыи])?\s.*(?<!\p{L})бар\s*$/iu.test(s);
  for (const id of Object.keys(NEAR) as NearId[])
    for (const m of s.matchAll(any(kindOf(id).words, 'giu'))) {
      const [start, end] = [m.index, m.index + m[0].length];
      // "Бар" is "there is".
      if (/^бар$/i.test(m[0]) && (kazakh || /^\s+ма(?!\p{L})/iu.test(s.slice(end)))) continue;
      if (!out.some((o) => o.start < end && o.end > start)) out.push({ id, start, end });
    }
  return out.sort((a, b) => a.start - b.start);
}
const BESIDE_BEFORE = /(?<!\p{L})(?:(рядом\s+со?|возле|около|у|недалеко\s+от|неподал[её]ку\s+от|вблизи|напротив|near|by|next\s+to|close\s+to|beside|opposite)|(в|во|внутри|in|inside))\s+(?:какого-нибудь\s+|любого\s+|the\s+|an?\s+)?$/iu;
const BESIDE_AFTER = /^\s*(?:(жанында|жанындағы|маңында|маңындағы|қасында|қасындағы)|(ішінде|ішіндегі))(?!\p{L})/iu;
const WITH_IT = /(?<!\p{L})(?:с|со|with)\s+(?:a\s+)?$/iu;
const NAMED = /^\s+(\p{Lu}[\p{L}\d’'-]*(?:\s+\p{Lu}[\p{L}\d’'-]*){0,2})/u;

/** Where to open one and where they are missing: ask-site. */
const OTHER = any(`не\\s*хватает|нехватк${w}|недоста${w}|открыть|построить|жетіспе${w}|жетпе${w}|аш(?:у|са|сам|уға)|lack(?:s|ing)?|missing|to\\s+(?:open|build)`);

/** The weather and events near a place are told by others. */
const SKY: ReadonlySet<string> = new Set(['quakes', 'fires', 'volcanoes', 'storms', 'floods', 'satellites', 'launches', 'aircraft', 'cameras', 'population', 'air', 'rain', 'snow', 'wind', 'temperature', 'weather']);

const tidy = (s: string) => s.replace(/[\s_,]+/g, ' ').trim();

/** Requests about what is around, by the words that only they have. */
export function readNearText(text: string): NearAsk | null {
  const plain = tidy(text.replace(/[«»"“”?!;:()]/g, ' ').replace(/[.,](?=\s|$)/g, ' '));
  if (!plain || plain.length > 200) return null;
  if (THIS.test(plain)) return { is: 'this' };
  if (OTHER.test(plain) || SKY.has(plainTopic(plain) ?? '') || foreign(fold(plain))) return null;

  let s = ` ${plain} `;
  const lacks: Lack[] = [];
  const cut = (r: RegExp) => {
    const next = s.replace(r, ' _ ');
    const found = next !== s;
    s = next;
    return found;
  };
  const nature = kindsIn(s).find((k) => NATURE.has(k.id));
  if (nature) {
    let rest = `${s.slice(0, nature.start)} _ ${s.slice(nature.end)}`;
    const traits: Trait[] = [];
    for (const [t, r] of TRAITS) {
      const next = rest.replace(r, ' _ ');
      if (next !== rest) traits.push(t);
      rest = next;
    }
    if (traits.length) {
      const { where, left } = placeIn(rest);
      if (where && !left) return { is: 'like', kind: nature.id, traits, where };
    }
  }

  const open = cut(new RegExp(ALWAYS.source, 'giu')) ? ('always' as const) : cut(new RegExp(OPEN.source, 'giu')) ? ('now' as const) : null;
  for (const [id, r] of LACKS) if (cut(r)) lacks.push(id);
  let cuisine: string | null = null;
  for (const [id, c] of Object.entries(CUISINES)) if (!cuisine && cut(any(c.words, 'giu'))) cuisine = id;

  s = s.replace(new RegExp(RATHER.source, 'giu'), ' ');
  let kinds = kindsIn(s);
  // "Hospitals and clinics" are looked for at once.
  const [first, second, third] = kinds;
  const pair = first && second && !third && first.id !== second.id && /^\s*(?:,|и|and|мен|бен|пен|және|или|or)\s+$/iu.test(s.slice(first.end, second.start)) && !WAY.test(s) && !BESIDE_BEFORE.test(s.slice(0, first.start)) ? { id: together(first.id, second.id), start: first.start, end: second.end } : null;
  // On the way: every kind that is named, and the two ends.
  if (kinds.length && (WAY.test(s) || (ROUTE.test(s) && WITH_STOPS.test(s)))) {
    let rest = s;
    for (const k of [...kinds].reverse()) rest = `${rest.slice(0, k.start)} ${rest.slice(k.end)}`;
    for (const r of [WAY, WITH_STOPS, ROUTE, SHOW]) rest = rest.replace(new RegExp(r.source, 'giu'), ' ');
    const ends = tidy(rest);
    const plan = ends && seen(ends).length ? (guess(`маршрут ${ends}`) ?? guess(`route ${ends}`)) : null;
    const [from, to] = plan?.do === 'route' && plan.places.length === 2 ? plan.places : [null, null];
    const ids = [...new Set(kinds.map((k) => k.id))].slice(0, 3);
    if (from && to) return { is: 'way', kinds: ids, from, to };
    // Without two ends it is the route on the map, when nothing else is said.
    if (!tidy(ends.replace(FILLER, ' ').replace(FILLER, ' ').replace(new RegExp(NOW.source, 'giu'), ' '))) return { is: 'way', kinds: ids, from: null, to: null };
    return null;
  }

  if (!kinds.length) {
    if (ROUND.test(plain)) {
      const { where, left } = placeIn(s.replace(any("что|чего|интересного|полезного|находится|покажи|скажи|расскажи|места|what['’]?s?|interesting|there|не(?:лер)?|бар", 'giu'), ' '), true);
      if (where && !left) return { is: 'round', where };
    }
    // "What is open now".
    if (open && (NOW.test(s) || HERE.test(s) || ME.test(s)) && any("что|где|какие|не|нелер|what|what['’]s|where|which|anything").test(plain)) {
      const { where, left } = placeIn(s.replace(any("что|где|какие|нелер|what['’]?s?|where|which|anything|заведени\\p{L}*", 'giu'), ' '));
      if (where && !left) return { is: 'find', kind: null, where, open, beside: null, cuisine, lacks, q: null, one: false };
    }
    if (!cuisine) return byName(plain, s, open, lacks);
  }

  if (COUNT.test(s) && (kinds.length === 1 || pair)) {
    const k = pair ?? kinds[0]!;
    if (k.id === 'airport') return null;
    const { where, left } = placeIn(`${s.slice(0, k.start)} _ ${s.slice(k.end)}`.replace(new RegExp(COUNT.source, 'giu'), ' '));
    return where && !left ? { is: 'count', kind: k.id, where } : null;
  }

  // "A café by a park": the second is where, unless it has a name of its own.
  let beside: { kind: NearId; inside: boolean } | null = null;
  let around: string | null = null;
  if (kinds.length > 1 || (kinds.length === 1 && cuisine))
    for (const k of kinds) {
      const before = BESIDE_BEFORE.exec(s.slice(0, k.start));
      const after = BESIDE_AFTER.exec(s.slice(k.end));
      const withIt = k.id === 'parking' ? WITH_IT.exec(s.slice(0, k.start)) : null;
      if (!before && !after && !withIt) continue;
      const own = after ? null : NAMED.exec(s.slice(k.end));
      const [start, end] = [k.start - (before ?? withIt ?? [''])[0]!.length, k.end + (after ?? own ?? [''])[0]!.length];
      if (own) around = `${k.id === 'metro' ? 'метро' : s.slice(k.start, k.end).toLowerCase()} ${own[1]}`;
      else beside = { kind: k.id, inside: !!(before?.[2] ?? after?.[2]) };
      s = `${s.slice(0, start)} _ ${s.slice(end)}`;
      break;
    }
  kinds = pair ? [pair] : kindsIn(s);
  if (kinds.length > 1) return null;
  const kind = kinds[0];
  if (!kind && !cuisine) return null;
  // "Pineapple on a pizza" is not a wish to go out.
  if (!kind && ![SHOW, HERE, ME, DRAWN, DISTRICT, TOWN].some((r) => r.test(s))) return null;
  const id: NearId = kind?.id ?? 'food';

  const named = kind && NAMED.exec(s.slice(kind.end));
  const rest = kind ? `${s.slice(0, kind.start)} _ ${s.slice(kind.end)}` : s;
  const close = [HERE, ME, DRAWN, DISTRICT].some((r) => r.test(rest));
  const asked = SHOW.test(rest) || !!open || !!beside || !!cuisine || lacks.length > 0;
  if (LAND_ONLY.has(id) && !close && !beside && !open) return null;
  const isPlace = !!named && seen(named[1]!).length > 0;
  // "The museum Louvre": a thing with a name, and not all of its kind.
  if (named && !isPlace && !close && !open) return null;
  const q = named && !isPlace ? named[1]! : null;
  let { where, left } = placeIn(q ? rest.replace(q, ' ') : rest);
  if (around && where) [where, left] = [{ in: 'place', name: around, around: true }, ''];
  if (!where || left) return null;
  // A word alone, "pharmacy", asks for it as well; a word that is mostly a part of names does not.
  const said = where.in === 'place' && /(?<!\p{L})(?:в|во|in|at|near)\s|\p{L}{2}[дт][аеә](?:ғы|гі)?(?!\p{L})/iu.test(rest);
  if (!asked && !close && !said && !kindOf(id).foot && !kindOf(id).aside) return null;
  return { is: 'find', kind: id, where, open, beside, cuisine, lacks, q, one: ONE.test(rest) };
}

/** "The nearest Magnum": a name and nothing of what it is. */
function byName(plain: string, s: string, open: 'now' | 'always' | null, lacks: Lack[]): NearAsk | null {
  if (!ONE.test(s) || topicOf(plain)) return null;
  const { left } = placeIn(s, false, true);
  if (!left || left.split(' ').length > 2 || seen(left).length || !/^\p{Lu}/u.test(left)) return null;
  return { is: 'find', kind: null, where: { in: ME.test(s) ? 'me' : 'here' }, open, beside: null, cuisine: null, lacks, q: left, one: true };
}

/** Where, of what is left of the words; `left`: what is still not understood. */
function placeIn(rest: string, around = false, free = false): { where: NearWhere | null; left: string } {
  let s = rest;
  const has = (r: RegExp) => {
    const next = s.replace(new RegExp(r.source, 'giu'), ' _ ');
    const found = next !== s;
    s = next;
    return found;
  };
  let where: NearWhere | null = null;
  const centre = has(CENTRE);
  const near = around || centre || HERE.test(s) || /(?<!\p{L})(?:возле|около|у|near|around|жанында|маңында)(?!\p{L})/iu.test(s);
  if (has(DRAWN)) where = { in: 'drawn' };
  else if (has(ME)) where = { in: 'me' };
  else if (has(DISTRICT)) where = { in: 'district' };
  else if (has(TOWN)) where = { in: 'town' };
  else if (has(VIEW)) where = { in: 'view' };
  has(HERE);
  has(NOW);
  has(SHOW);
  // A preposition or an ending tells a place, also in small letters.
  const located = /(?<!\p{L})(?:в|во|на|у|возле|около|от|к|до|in|at|near|around|by|to)\s+(?=\p{L})|\p{L}+[дт][аеә](?:ғы|гі)?(?!\p{L})|жанында|маңында|қасында|айналасында/iu.test(s);
  const words = tidy(
    s
      .replace(/(?<!\p{L})(New|Нов\p{L}{2,3}|Los|San|Las|Нью|Лос|Сан|Усть|Санкт) (?=\p{Lu})/gu, '$1~')
      .replace(FILLER, ' ')
      .replace(FILLER, ' ')
      .replace(/(?<!\p{L})(?:в|во|на|по|у|возле|около|от|к|до|со?|вокруг|рядом|недалеко|жанында\p{L}*|маңында\p{L}*|қасында\p{L}*|айналасында\p{L}*)(?!\p{L})/giu, ' ')
      .replace(/~/g, ' '),
  );
  if (!words) return { where: where ?? { in: centre ? 'town' : 'here' }, left: '' };
  if (free || where) return { where: where ?? { in: 'here' }, left: words };
  const size = words.split(' ').length;
  const spots = seen(words);
  const whole = spots.length === 1 && spots[0]!.end - spots[0]!.start >= words.length - 2;
  if (whole || (size <= 4 && (/^\p{Lu}/u.test(words) || (located && size <= 2)))) return { where: { in: 'place', name: whole ? spots[0]!.name : words, around: near }, left: '' };
  return { where: null, left: words };
}
