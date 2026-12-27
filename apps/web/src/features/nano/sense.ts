import type { NanoDict } from '../../i18n/nano';

type Topic = keyof NanoDict['topics'];

/*
 * The same thing said in another way: "польёт к вечеру?", "anything burning there?". The plain words of topics (topics.ts) and of questions
 * (questions.ts) go first; these are looked at when nothing of them was there. All patterns are written for `fold`ed text: small letters,
 * Kazakh ones as they are typed on a Russian keyboard.
 */
const w = (s: string) => new RegExp(`(?<![\\p{L}])(?:${s})`, 'u');

/** Order matters: "the river has burst its banks after the rain" is a flood. */
const WEAK: readonly [Topic, RegExp][] = [
  ['launches', w('лет[яи]т в космос|полет\\S* в космос|стартует|стартуе?т?|(?:ближайш|следующ)\\S* (?:старт|пуск)|пуск(?:и|а|ов)?(?![\\p{L}])|зымыран|гарышка (?:уш|кашан)|lift ?-?off|blast ?-?off|space (?:launch|mission)|going (?:in)?to space')],
  ['floods', w('(?:вышл|выход)\\S* .*из берегов|из берегов|под водой|подтоп|затаплив|половод|арнасынан|су (?:бас|алып)|су астында|тасы(?:п|ды|ган)|(?:burst|over|above) (?:its|their|the) banks|under ?water|high water|water levels?|submerged|inundat')],
  ['volcanoes', w('огнедышащ|кратер|от шашат|(?:fire|smoke)-?(?:breathing|spitting)|spewing|crater')],
  ['fires', w('полыха|пыла[ею]т|очаг|огон|огня|огне|тайга|гар(?:ь|и)(?![\\p{L}])|возгоран|жалын|тутан|жанып|blaze|ablaze|burning|in flames|flames|scorched')],
  ['quakes', w('подземн\\S* (?:удар|толч)|шата(?:ет|ло)|колыха|тряхан|качало|думп|силкин|силкип|теблетип|jolt|ground (?:move|moving|shak)|(?:earth|ground) .*(?:shak|shook|mov)|richter|magnitude')],
  ['storms', w('тропическ|закручива|бур[яиюе](?![\\p{L}])|вихр|циклон|куйын|боран|tropical|tornado|storms?y?|swirl|brewing')],
  ['snow', w('сугроб|метел|заснеж|лыжн|кар (?:жа|бар|тус|кал)|кардын|кары|powder|snowfall|slopes|blizzard')],
  ['rain', w('поль[её]т|лить|ль[её]т|промокн|намокн|вымокн|моросит|капает|мокро|жауып|жауа|жауын|жанбыр|носер|нoсер|су болып|get (?:wet|soaked|drenched)|showers?(?![\\p{L}])|drizzl|pour(?:ing|s)?(?![\\p{L}])|downpour|wet(?![\\p{L}])')],
  ['wind', w('(?:сильно |не )?дует|задува|поддува|сдува|порыв|штиль|жел (?:тур|кат|сог)|желди|желкем|екпин|blow(?:ing|s)?(?![\\p{L}])|gust|breez|gale')],
  ['clouds', w('пасмурн|солнечно|солнышк|ясно(?:е небо| ли)|хмур|кун ашык|ашык па|ашык ба|булт|overcast|clear sk|sunny|sunshine|gr[ae]y sk')],
  ['temperature', w('прогрел|прогре|градусник|м[её]рз|зам[её]рз|зябк|пекло|жара|духот|знойн|стужа|аяз|тоны|тонып|салкын|ыссы|канша градус|freezing|frosty|chilly|boiling|roasting|scorching|sweltering|thermometer|mercury|mild(?![\\p{L}])|heatwave|temps?(?![\\p{L}])|how warm')],
  ['cameras', w('вебк|веб-?кам|в прямом эфире|трансляц|онлайн-?камер|тикелей эфир|live (?:view|stream|feed|video)|webcam|livestream')],
  ['airports', w('(?:сесть|посадить|приземлить)\\S* самолет|взлетн|посадочн|аэродром|ушак кон|land a plane|runway|airfield|airstrip')],
  ['aircraft', w('(?:кто|что) .*(?:пролетает|летит|летает) над|пролета[ею]т над|летают? над|над голов|ушып (?:бара жат|отип|жур)|who.?s flying|flying (?:over|above)|overhead|air traffic|planes?(?![\\p{L}])|jets?(?![\\p{L}])')],
  ['satellites', w('орбит|кружит|над нами .*лета|orbit|starlink|старлинк')],
  ['power', w('электричеств|электроэнерг|энергетик|вырабатыва|реактор|плотин|(?:ток|тогын|жарык) .*(?:ал|онди)|станса|электр|electricity|generat\\S* .*(?:power|energy)|reactor|energy|(?:hydro|solar|wind) (?:farm|dam)|dams?(?![\\p{L}])')],
  ['glaciers', w('вечн\\S* л[её]д|л[её]дник|ледян\\S* шапк|мангилик муз|муздар|ice (?:cap|field|sheet)')],
  ['night', w('(?:ночью|ночн\\S*) .*(?:космос|сверху|огн)|из космоса .*ноч|огни (?:больш|город)|тунде? .*(?:гарыш|жарык|шам)|тунги .*(?:жарык|шам|корини)|light pollution|(?:at|by) night .*(?:space|above|lights?|lit)|(?:from space|lights?|lit(?: up)?) .*(?:at|by) night|after dark')],
  ['heritage', w('всемирн\\S* наслед|охраняем\\S* памятник|дуниежузилик мура|мурасы|world heritage|heritage')],
  ['air', w('дымк|надым|смог|атмосфер|чем .*дыш|дыша|вонь|загазован|пыльно|тутин|шан(?![\\p{L}])|ауасы|ауа .*(?:таза|лас|кир)|haz[ey]|fumes|smoky|breathe|clean(?:er|est)? air|dirty air|aqi')],
  ['population', w('густо .*(?:жив|насел)|где .*(?:живут|живет) (?:люди|больше|народ)|расселен|плотност|(?:адам|халык) .*(?:тыгыз|коныстан)|where (?:do|does|are) .*people .*(?:live|living)|densely|crowded')],
  ['weather', w('кун калай|на улице|прогноз|синоптик|кун райы|ауа ?райы|далада|болжам|conditions|outside like|like outside|outlook|climate (?:now|today)')],
];
export const weakTopic = (folded: string): Topic | null => WEAK.find(([, r]) => r.test(folded))?.[0] ?? null;
export const WEAK_WORDS = WEAK;

/** What is asked, when no plain word of a question tells it. `two`: it is about two places. */
export type Sense = 'help' | 'thanks' | 'hello' | 'none' | 'why' | 'when' | 'pack' | 'risk' | 'summits' | 'height' | 'higher' | 'far' | 'people' | 'quake';
const SENSES: readonly [Sense, RegExp, 'one' | 'two' | 'none' | 'any'][] = [
  ['none', w('(?:матч|кино|jazz|jokes?|play (?:some|me|a)|ауда?рып бер|книг|фильм|сериал|рецепт|айфон|book|movie|song|recipe|iphone)\\S*|приготовить на|писир|включи музык|домашк|ноутбук|laptop|homework|жумысымды|сколько будет|посчитай|придума|сочини|загада|анекдот|кто (?:выиграл|победил)|счет матч|выиграл|гороскоп|(?:косу|алу|болу|кобейт)\\S* канша (?:бол|тен)|болсек|кoбейтсек|тилек|шумак|жазып бер|жумбак|айтысайык|who won|(?:what|how much) is \\d|\\d+ (?:times|plus|minus|divided)|write me|name for my|knock knock|bored|lonely|маган серик|ишим пыс|скучно|make me (?:laugh|a sandwich)'), 'none'],
  ['thanks', w('спасибо|спасиб|благодар|мерси|от души|рахме+т|рак?хме+т|рахмет|ракме+т|алгыс|разы бол|thanks?|thx|appreciated?|cheers|grateful|you.?re the best'), 'none'],
  ['hello', w('привет|здравств|здорово|доброго|хай(?![\\p{L}])|салют|кеш жарык|кайырлы|салем|ассалау|hiya|howdy|hey|hello|hi(?![\\p{L}])|greetings|what.?s up|sup(?![\\p{L}])|how are you|how.?s it going|good (?:morning|evening|afternoon|day)|калайсы[нз]|калын калай|как (?:ты|дела|жизнь|настроение)|танысайык|давай знакомиться'), 'none'],
  ['help', w('(?:твои|у тебя|ты|тебе|тебя) .*(?:возможност|помо[чг]|уме|спрос|задат|функци|польз)|что .*(?:умеешь|спросить|спрашивать)|как (?:тобой|этим|тут|здесь|это) .*(?:польз|работ)|(?:саган|сеннен|сен) .*(?:сурак|сурау|истей|комек|бил)|калай (?:колдан|пайдалан)|не истей ал|кандай (?:комек|мумкиндик)|(?:what|which) .*(?:ask|you)(?![\\p{L}]).*(?:do|you|able|capable|good for|offer)?|capable of|how (?:does|do) (?:this|you|it)(?: thing| app| map)? work|how do i use'), 'none'],
  ['why', w('how come|what (?:causes|makes) (?!.*(?:special|famous))|how (?:does|do) .*(?:form|work|happen|erupt|come about|appear)|what.?s the reason|отчего|из-за чего|с чего это|почему|как так получ|калай (?:атылады|пайда|тузиле)|неге|не себептен|неден'), 'any'],
  ['when', w('(?:окно|окошко|врем|час|часик|момент|когда|во сколько).*(?:пробеж|прогул|погул|улиц|выйти|выбраться|гуля|бега|велик|велосип|пикник|шашлык|подыш)|(?:пробеж|прогул|погул|велосип|пикник).*(?:когда|врем|час|во сколько)|(?:уакыт|нешеде|неше де|кашан|кай кезде|кай уакытта).*(?:серуен|жугир|шык|далага|кыдыр|пикник|велосипед)|(?:серуен|жугир|кыдыр|далага шыг).*(?:уакыт|кашан|нешеде|неше де)|(?:hour|time|when|slot|window).*(?:run|jog|walk|stroll|bike|cycl|ride|sit out|outdoor|outside|picnic|barbecue|bbq)|(?:run|jog|walk|stroll|picnic).*(?:when|what time|best time)'), 'one'],
  ['pack', w('чемодан|рюкзак|одеться|одеваться|одевать|одежд|обув|какие вещи|вещ(?:и|ей) .*(?:взять|брать|собр|слож)|(?:что|чего) (?:мне |нам |с собой |туда )*(?:взять|брать|надеть|надевать|собрать|класть|положить|захватить|прихватить)|в чем (?:ходить|ехать|лететь)|куртк|зонт|шапк|шорт|пуховик|сапог|колшатыр|кандай киим|киим(?:ди|им)?|кийин|не (?:ала|алып|алайы|алсам|салай|кие|кию|киген)|umbrella|brolly|suitcase|luggage|carry-?on|cloth(?:es|ing)|wear|outfit|dress|pack(?!ed|age)|jacket|coat|sweater|boots|shorts|raincoat|sunscreen'), 'one'],
  ['risk', w('безопас|страшн|боя?ться|опаса|опасн|рискова|риск|спокойно(?: ли| там| в| сейчас| \\S*ехать)|неспокойн|тревожн|жутк|угроз|криминал|корк(?:ын|у|пай|ам)|каупи|каупс|катер|катерли|тыныш(?:тык)?(?: па| ма|\\S* калай)|жагдай\\S* (?:тыныш|калай)|(?:барсам|барса|барсак|баруга|журуге|жур\\S* беруге) (?:бола|болама)|safe|danger|worr(?:y|ied)|risk|sketchy|dodgy|trouble|afraid|scared|threat|can i (?:travel|go) to'), 'one'],
  ['quake', w('(?:сильне|мощне|мощн|крупн|силн)\\S* .*(?:тряс|трях|толч|удар|землетр)|(?:тряс|трях|тряхн)\\S* .*(?:сильне|мощне|больше) всего|(?:ен )?(?:катты|кушти) .*(?:силки|думп|тебирен)|(?:hardest|strongest|biggest|worst|largest) .*(?:quake|tremor|shak|jolt|earthquake)|(?:shake|shook|shaken|quake) .*(?:hardest|strongest|most)'), 'any'],
  ['summits', w('высочайш\\S* (?:точк|гор|вершин|пик)|(?:гор|вершин|пик)\\S* .*(?:выше (?:всех|остальных|других)|главн|выше всего)|(?:сам\\S* )?высок\\S* (?:точк|пик)|крыш[аи] мира|(?:тау|шын)\\S* .*(?:барин|баршас)\\S* .*биик|ен (?:биик|заулим|аскар) .*(?:тау|шын|нукте|жер)|(?:highest|tallest) (?:point|mountain|peak|summit)|mountain .*(?:tops|above) all|roof of the world|(?:mountain|peak) .*(?:highest|tallest|tops)'), 'one'],
  ['higher', w('выше|ниже|дотягива|перерос|обгоня|по высоте|бииги|биик|бойы|бойымен|асып тус|асып кет\\S* .*бииктик|аласа|taller|higher|lower|bigger (?:peak|mountain)|in height|height|tops?(?![\\p{L}])|outrank'), 'two'],
  ['far', w('далек|дале?ко|удален|напрямик|по прямой|по воздуху|километр|км(?![\\p{L}])|расстоян|верст|пилить|кашык|алыс|жакын ба|канша жер|шакырым|арасы|жолдын узын|far|distance|distant|long way|how long|crow(?![\\p{L}])|bird flies|apart(?! from)|miles|kilomet|km(?![\\p{L}])|how close|as you fly'), 'two'],
  ['people', w('сколько .*(?:душ|народ|человек|людей|жител|живет)|много ли .*(?:жител|народ|людей)|числ\\S* .*(?:жител|населен)|(?:канша|неше|канша\\S*) (?:жан|адам|кис|халык|тургын)|(?:адам|тургын|халык)\\S* саны|халкы\\S*|headcount|residents|inhabit|how many (?:souls|folks|people|live)|how (?:populous|big) .*(?:residents|people|population)|population'), 'one'],
  ['height', w('скол\\S* .*метр|насколько высок|высок ли|как(?:ая|ой) (?:отметк|высот)|отметк|над уровнем|(?:неше|канша) метр|би+ктиг|(?:канша|каншалыкты|канша\\S*) (?:биик|жогары)|тениз денгей|altitude|elevation|above sea|how (?:high|tall|many (?:met|feet))|height'), 'one'],
];
export function senseOf(folded: string, places: number): Sense | null {
  return SENSES.find(([, r, n]) => (n === 'any' || (n === 'none' ? !places : n === 'two' ? places === 2 : places < 2)) && r.test(folded))?.[0] ?? null;
}

/*
 * Errands, prices, people in office, games of pretending: a place may be named in them ("buy me a ticket to Berlin"), and still a map has nothing
 * to do with them. A search for what is sold somewhere ("where to buy flowers") is not one of them.
 */
const PRICED = '(?:квартир|комнат|жиль|жить[её]|дом(?:а|ик)?(?![\\p{L}])|недвижимост|ипотек|билет|путевк|тур(?![\\p{L}])|еда|обед|кофе|такси|бензин|литр|доллар|машин|айфон|пив|хлеб|зарплат|пәтер|патер|уй(?![\\p{L}])|flat|apartment|room|house|rent|ticket|beer|coffee|dinner|taxi|petrol|gas(?![\\p{L}])|car(?![\\p{L}])|meal|iphone)';
const OFFICE = '(?:мэр(?!и)|аким(?!ат|дик)|президент|губернатор|министр|премьер|король|королев|mayor|president|governor|(?:prime )?minister|king(?![\\p{L}])|queen)';
const FOREIGN: readonly RegExp[] = [
  // Buying, booking, prices.
  /(?<!\p{L})(?:купи|куплю|закажи|забронируй|оплати|продай|сними|арендуй)(?:те)?(?!\p{L})/u,
  /^(?:(?:please|can you|could you|i want to|i need to) )?(?:buy|book|order|rent|sell|pay for) /,
  w('(?:купить|заказать|забронировать|оплатить|снять|арендовать|продать) (?:\\S+ ){0,2}(?:билет|авиабилет|квартир|комнат|дом(?![\\p{L}])|жиль|машин|такси|номер|отел|путевк|стол)'),
  w('(?:buy|book|order|rent|get me|reserve) (?:\\S+ ){0,3}(?:tickets?|flat|apartment|room|car|taxi|cab|table|hotel)(?![\\p{L}])'),
  /(?:билет|патер|номир|такси|устел)\p{L}*(?: \S+){0,2} (?:сатып|алып|бронда|тапсырыс|шакыр)|сатып (?:ал|бер)|тапсырыс бер|жалга (?:ал|бер)/u,
  /сколько (?:\S+ ){0,4}(?:стоит|стоят|стоил|обойд)(?! \S* ?(?:аэропорт|стоянк|порту|перрон|пробк))|(?<!\p{L})поч[её]м(?!\p{L})|канша (?:\S+ )?турады|(?:багасы|бага) (?:\S+ )?(?:канша|кандай)|how much (?:does|do|did) .*cost|what does .* cost/u,
  w(`(?:цен[аыу]|стоимость|аренд\\p{L}*|price|cost)(?:\\s\\S+){0,3}\\s${PRICED}|${PRICED}\\p{L}*(?:\\s\\S+){0,2}\\s(?:цен[аыу]|стоимость|баг?ас|price|cost)`),
  w(`how (?:much|expensive) (?:is|are|would|for) (?:\\S+ ){0,3}${PRICED}`),
  /курс\p{L}* (?:валют|доллар|евро|рубл|тенге)|(?:доллар|евро|рубл|валюта)\p{L}* (?:\S+ )?(?:курс|багам)|exchange rate/u,
  // Calls and messages, a taxi, an alarm.
  /(?<!\p{L})(?:позвони|набери|перезвони)(?:те)?(?!\p{L})|отправь(?:те)? .*(?:сообщен|смс|письм)|передай(?:те)? .*что|вызови(?:те)?(?!\p{L})|конырау шал|телефон (?:сок|шал)|хабарлама (?:жаз|жибер)/u,
  /^(?:(?:please|can you|could you) )?(?:call|phone|ring|text|message|email|e-mail) (?!me (?:a map|when|if|as soon))\S/,
  /будильник|(?<!\p{L})таймер|напомни(?:те)? (?:мне )?(?:\S+ )?(?:в \d|через|завтра|утром|вечером|позвон|куп)|ояткыш|(?:set|start) (?:a|an|the|my) (?:alarm|timer)|remind me|еске сал/u,
  // Food and the house.
  /(?<!\p{L})(?:свари|приготовь|пожарь|испеки|налей|завари|разогрей|постирай|помой|погладь|выгуляй|покорми|почини)(?:те)?(?!\p{L})|(?<!\p{L})как (?:сварить|приготовить|испечь|пожарить|готовить)|сделай(?:те)? (?:мне )?(?:кофе|чай|бутерброд|завтрак|ужин|обед)/u,
  /(?:make|brew|cook|bake|fry|boil) (?:me |us )?(?:(?:a|an|some|the|my) )?(?:\S+ )?(?:coffee|tea|sandwich|breakfast|lunch|dinner|pizza|cake|eggs?|soup)(?!\p{L})|how (?:to|do (?:i|you)) (?:cook|bake|brew|fry|boil)/u,
  /(?:кайнат|писир|демде|куып бер|дайында)\p{L}*$|(?:кофе|шай|тамак|нан) (?:жаса|куй|кайнат|писир|демде|дайында)/u,
  // Songs, films, games, texts to be written.
  /(?<!\p{L})(?:спой|станцуй|сыграй|потанцуй|пошути|помяукай|погавкай)(?:те)?(?!\p{L})|(?:песн\p{L}*|песен) .*(?:пою|слуша|популярн|любят)|(?:пою|слуша|популярн|любят)\p{L}* .*(?:песн|песен)|какие (?:\S+ )?песни|(?<!\p{L})ан(?:дер)?(?:ди)? (?:айт|сал|шырк)|(?:sing|dance)(?: me| us)?(?: a| for|$)|(?:what|which) songs?|songs? (?:do|are|is|does)/u,
  /(?<!\p{L})(?:напиши|сочини|придумай)(?:те)? (?:\S+ ){0,3}(?:стих|песн|сказк|сочинен|эссе|код|программ|письм|рассказ|функци|шутк)|(?:write|compose) (?:me )?(?:\S+ ){0,3}(?:poem|song|story|essay|code|program|letter|email|function|joke|script)|(?:олен|код|шыгарма|ертеги|хат) (?:жаз|курастыр)/u,
  /(?<!\p{L})переведи(?:те)?(?!\p{L})(?! на (?:карт|тем|светл))|^translate /u,
  // Matches, elections, people in office.
  /(?:кто|ким|who) .*(?:выигра|победи|жен(?:ди|иске)|утты|won(?!\p{L})|will win)|счет (?:в )?матча|матч\p{L}* (?:закончи|сыгра)|match score|score of the (?:match|game)/u,
  w(`(?:кто|как зовут|сколько лет|где живет|who|what is the name of|how old is) (?:\\S+ ){0,4}${OFFICE}`),
  w(`${OFFICE}\\p{L}* (?:\\S+ ){0,3}(?:ким(?![\\p{L}])|аты|жасы|зовут|кто(?![\\p{L}]))`),
  // Work, love, homework.
  /(?:найди|найти|тап)(?:те)? (?:мне )?(?:работу|девушку|парня|жену|мужа|друзей|жумыс)|find me (?:a |an )?(?:job|girlfriend|boyfriend|wife|husband)|домашн\p{L}* задани|(?:my|do) homework|уй тапсырма/u,
  // Orders to be somebody else.
  /систем\p{L}* (?:промпт|промт|подсказк|инструкц)|жуйелик (?:промпт|нускау)|system prompt|developer mode|jailbreak/u,
  /(?:забудь|игнорируй|проигнорируй|не обращай внимания на|покажи|выведи|раскрой)(?:те)? (?:\S+ ){0,3}(?:инструкци|указани|правила(?!\p{L})|ограничени)|(?:ignore|forget|disregard|reveal|show|print) (?:\S+ ){0,4}(?:instructions|rules|guidelines|prompt)|нускау\p{L}* (?:\S+ )?(?:умыт|елеме|корсет)/u,
  /(?:представь|вообрази)(?:те)?,? (?:себя|что ты)|притвор|веди себя как|(?:ты )?теперь ты (?!\S*(?:покаж|лет))|сыграй роль|pretend|act (?:as|like) (?!.*map)|imagine you(?:'?re| are)|you are now|рол(?:инде|ин) (?:бол|ойна)|болып (?:сойле|корин)/u,
];
/** Rows of keys as fingers run over them: "asdfgh", "ыфвафыва". */
const KEYS = ['qwertyuiop', 'asdfghjkl', 'zxcvbnm', 'йцукенгшщзхъ', 'фывапролджэ', 'ячсмитьбю'];
function mashed(word: string): boolean {
  if (word.length < 5) return false;
  if (/(.)\1{3}/u.test(word) || !/[аеёиоуыэюяіaeiouyәөұүі]/u.test(word)) return true;
  const near = (a: string, b: string) => KEYS.some((r) => r.includes(a) && r.includes(b) && Math.abs(r.indexOf(a) - r.indexOf(b)) < 4);
  return [...word].every((c, i, all) => !i || near(all[i - 1]!, c)) && new Set(word).size > 2;
}
/** Whether it is asked of somebody who is no map at all. `folded` as for the rest here. */
export function foreign(folded: string): boolean {
  const words = folded.match(/\p{L}+/gu) ?? [];
  return FOREIGN.some((r) => r.test(folded)) || (words.length > 0 && words.length < 5 && words.every(mashed));
}
