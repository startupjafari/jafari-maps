import type { Move } from './camera';
import type { Place } from './facts';
import type { Light } from './light';
import { guess, type Plan, type Topic, topicOf } from './plan';
import type { Doing, Reader, Turn } from './turns';

/** What goes on from the last request. */
export type Talk =
  | { do: 'move'; moves: Move[]; far: number }
  | { do: 'light'; light: Light | null }
  /** `known`: places of the last request, beside their names in the plan; the others are to be found. */
  | { do: 'plan'; plan: Plan; known: (Place | undefined)[]; light?: Light }
  | { do: 'again' | 'next' | 'back' | 'on' }
  | { do: 'lost'; why: 'nothing' | 'withWhat' | 'where' };

const MOST = 6;
const plain = (s: string) => s.toLowerCase().replace(/ё/g, 'е').replace(/[^a-zа-яәғқңөұүһі0-9]+/g, ' ').trim();
const words = (s: string) => new Set(s.split(' '));

// ------------------------------------------------------------------ the camera --

const NORTH: Move = { to: 'shift', side: 0 };
const EAST: Move = { to: 'shift', side: 90 };
const SOUTH: Move = { to: 'shift', side: 180 };
const WEST: Move = { to: 'shift', side: 270 };
const on = (side: 0 | 90 | 180 | 270): Move => ({ to: 'shift', side, screen: true });
/** Groups of words that mean one movement. */
const MOVES: readonly [string, Move][] = [
  ['ближе поближе приблизь приблизься приблизить приблизиться приближай приблизьте увеличь увеличить крупнее покрупнее ниже closer nearer enlarge lower zoomin жакын жакында жакындат жакындау жакынырак ірірек төменірек', { to: 'closer' }],
  ['дальше подальше отдали отдались отдалить отдалиться отдаляй отдалите уменьши уменьшить мельче помельче выше повыше farther further away higher zoomout алыс алыста алыстат алыстау алысырак биігірек', { to: 'farther' }],
  ['сверху top above overhead birdseye үстінен жогарыдан төбесінен', { to: 'top' }],
  ['сбоку наклони наклонись наклонить tilt sideways oblique қырынан кырынан еңкейт кисайт', { to: 'tilt' }],
  ['вокруг кругом облети обойди around orbit circle айнал айналдыр айналып айналасын айналасынан', { to: 'around' }],
  ['повернись поверни поворот повернуть повернуться поворачивай развернись разверни turn rotate spin бұрыл бұр', { to: 'turn' }],
  ['севернее север northward northwards north northern солтүстік солтүстікке солтүстігірек', NORTH],
  ['восточнее восток eastward eastwards east eastern шығыс шығысқа шығысырақ', EAST],
  ['южнее юг southward southwards south southern оңтүстік оңтүстікке оңтүстігірек', SOUTH],
  ['западнее запад westward westwards west western батыс батысқа батысырақ', WEST],
  ['левее влево налево слева left солға солырақ', on(270)],
  ['правее вправо направо справа right оңға оңырақ', on(90)],
  ['вверх up жоғары', on(0)],
  ['вниз down төмен', on(180)],
];
/** `қ` and `к`, `ғ` and `г` are often written one for the other. */
const loose = (w: string) => w.replace(/қ/g, 'к').replace(/ғ/g, 'г');
const MOVE_OF = new Map(MOVES.flatMap(([list, m]) => list.split(' ').map((w) => [loose(w), m] as const)));
const LITTLE = words('немного немножко чуть чуток слегка капельку bit little slightly сәл аздап кішкене');
const MUCH = words('намного гораздо сильно сильнее значительно much lot far way көбірек қаттырақ әлдеқайда');
const MORE = words('еще more again тағы');
const BACK = words('назад обратно back кері артқа');
/** Said beside a movement and meaning nothing by itself. */
const BESIDE = words(
  'ну а и да ок так давай давайте можно можешь пожалуйста плиз ка теперь потом сейчас покажи показать посмотри посмотреть посмотрим сделай взгляни вид камера камеру камерой карту карта картинку подлети подлетай полети полетай лети слетай отлети отойди подойди подвинь подвинься сдвинь сдвинься двигай двигайся смести сместись перемести переместись перейди иди пойди летим мне нас нам на в к с по его ее их это эту этот этого него нее них место места там тут здесь туда сюда город города гору горы под углом строго прямо градусов сторону стороне круг кругами ' +
    'ok now then and please can could you show me us look view see from the a an it this that of to at in on camera map move go fly pan shift get come take little place city there here side by degrees full angle direction ' +
    'енді ал мен және маған бізге көрсет карай қара қарайық камера камераны картаны осы оны мұны сол жер жерді жақ жаққа жақтан қарай шы ші тұрып бір өтінемін ұш жылжы жылжыт бұрышпен',
);
/** Two words that mean one. */
const JOINED: readonly [RegExp, string][] = [
  [/\bzoom (?:it |the map |me )?in\b|\bmove in\b/g, 'zoomin'],
  [/\bzoom (?:it |the map |me )?out\b|\b(?:pull|move|zoom) back\b/g, 'zoomout'],
  [/\bbird ?s? eye\b/g, 'birdseye'],
  [/\bright now\b/g, 'now'],
  [/\bon the side\b|\bfrom the side\b/g, 'sideways'],
  [/с (?:высоты )?птичьего полета|с высоты/g, 'сверху'],
  [/сол жақ(?:қа|тан)?/g, 'солға'],
  [/оң жақ(?:қа|тан)?/g, 'оңға'],
];

function readMove(low: string): Talk | null {
  const said = JOINED.reduce((s, [from, to]) => s.replace(from, to), low).split(' ');
  // "немного" leaves the bearing in peace only when it stands beside a movement.
  let [far, angle]: [number, number | null] = [1, null];
  const moves: Move[] = [];
  let [back, turning] = [false, false];
  for (const w of said) {
    const bare = w.replace(/(?:ш[ыі]|ыңыз|іңіз|ңыз|ңіз)$/, '');
    const move = MOVE_OF.get(loose(w)) ?? MOVE_OF.get(loose(bare));
    if (move?.to === 'turn') turning = true;
    else if (move) moves.includes(move) || moves.push(move);
    else if (LITTLE.has(w)) far = 0.5;
    else if (MUCH.has(w)) far = 2;
    else if (BACK.has(w)) back = true;
    else if (/^\d{1,3}$/.test(w)) angle = Number(w);
    else if (!MORE.has(w) && !BESIDE.has(w) && !BESIDE.has(bare)) return null;
  }
  if (turning) {
    const side = moves.find((m) => m.to === 'shift');
    const rest = moves.filter((m) => m !== side);
    // "Turn around" is once round the place, "turn back" is to the other side.
    if (rest.some((m) => m.to === 'around')) return { do: 'move', moves: rest, far };
    const by = back ? 180 : angle;
    const turn: Move = side && !side.screen ? { to: 'turn', side: side.side } : { to: 'turn', by: (side?.side === 270 ? -1 : 1) * (by ?? 60) };
    return { do: 'move', moves: [turn, ...rest], far: by === null ? far : 1 };
  }
  if (back || angle !== null || !moves.length) return null;
  return { do: 'move', moves, far };
}

// -------------------------------------------------------------------- the light --

const LIGHTS: readonly [Light, RegExp][] = [
  ['night', /^(?:ночью|ночь|ночной|ночная|night|nighttime|түнде|түн|түнгі)$/],
  ['day', /^(?:днем|день|дневной|дневная|day|daytime|daylight|күндіз|күн|күндізгі)$/],
  ['sunset', /^(?:закате?|вечер|вечером|sunset|dusk|evening|кешке|кеш|кешкі)$/],
  ['sunrise', /^(?:рассвете?|утро|утром|sunrise|dawn|morning|таңертең|таң|таңғы)$/],
];
const NOW = /^(?:(?:как )?сейчас|как есть|now|as it is now|қазір|қазіргідей)$/;
/** The same words in a request that says more than the time. */
const WITH_LIGHT: readonly [Light, RegExp][] = [
  ['night', /(?:^|\s)(?:ночью|(?:at|by|during the) night|түнде)(?=\s|[?!.,]|$)/i],
  ['day', /(?:^|\s)(?:дн[её]м|(?:by|during the) day|in daylight|күндіз)(?=\s|[?!.,]|$)/i],
  ['sunset', /(?:^|\s)(?:на закате|(?:at|during) sunset|күн батқанда)(?=\s|[?!.,]|$)/i],
  ['sunrise', /(?:^|\s)(?:на рассвете|(?:at|during) (?:sunrise|dawn)|таң атқанда)(?=\s|[?!.,]|$)/i],
];

function readLight(low: string): Talk | null {
  const said = low.replace(/күн батқанда/, 'кеш').replace(/таң атқанда/, 'таң').replace(/^(?:а|ал|and|но|ну|енді) /, '');
  if (NOW.test(said)) return { do: 'light', light: null };
  const rest = said.split(' ').filter((w) => !BESIDE.has(w) && !/^(?:как|какой|выглядит|будет|how|what|does|is|about|during|қандай|ше|болса)$/.test(w));
  const light = rest.length === 1 && LIGHTS.find(([, r]) => r.test(rest[0]!));
  return light ? { do: 'light', light: light[0] } : null;
}

// ------------------------------------------------------------------ the meaning --

const AGAIN = /^(?:(?:а |ну |давай |покажи |сделай |show (?:it |me |that )?|do it |play it |оны |бәрін )*(?:еще раз(?:ок)?|повтори(?:ть|те)?|снова|заново|again|once more|one more time|repeat(?: it| that)?|тағы бір рет|тағы бір|қайтала(?:шы|ңыз|ңызшы)?|қайтадан)(?: пожалуйста| please| көрсет| көрсетші| покажи| сначала| это)?)$/;
const NEXT = /^(?:(?:а |ну |давай |покажи |к |перейди к |show |go to |the |me )*(?:следующ(?:ий|ая|ее|ую|ему|ей|его)|next)(?: one| place| место| город| страну| страна| stop| please| пожалуйста)?|келесі(?:сі|сін|сіне)?(?: жер| жерді| қала| қаланы)?(?: көрсет| көрсетші| өт)?)$/;
const PREVIOUS = /^(?:(?:а |ну |давай |покажи |к |вернись к |вернись на |show |go (?:back )?to |the |me )*(?:предыдущ(?:ий|ая|ее|ую|ему|ей|его)|previous|прошл(?:ый|ое|ую))(?: one| place| место| город| страну| stop| please)?|вернись(?: назад| обратно)?|назад|go back|back|алдыңғы(?:сы|сын|сына)?(?: жер| жерді| қала| қаланы)?(?: көрсет| көрсетші)?|артқа(?: қайт)?|кері қайт)$/;
const ON = /^(?:(?:давай |ну )*(?:продолжай|продолжи|продолжить|продолжаем|поехали дальше|давай дальше)|(?:go on|carry on|continue|keep going)(?: please)?|жалғастыр(?:а бер|шы|ыңыз)?)$/;

/** Leads on from what was said: "and in Rome?". */
const LEAD = /^(?:(?:ну|ок|ok|so)[\s,]+)?(?:(?:а|ал|and|но|but)(?=\s)\s*)?(?:(?:теперь|тогда|енді|now|then)(?=\s)\s*)?(?:(?:что насч[её]т|как насч[её]т|что с|что в|что там с|как там(?=\s)|what about|how about|and in|what of)\s+)?/i;
/** The same at the end of a phrase: "Рим ше?" */
const TAIL = /\s+(?:ше|ші|туралы ше|too|as well|also|тоже|также|instead)\s*[?!.]*$/i;
const THERE = /(?:^|\s)(?:там|тут|здесь|туда|сюда|в этом месте|в этом городе|в этой стране|there|here|in this (?:place|city|country)|онда(?:ғы)?|мұнда(?:ғы)?|осында(?:ғы)?|сонда(?:ғы)?|(?:сол|осы|бұл|ол) жер(?:де|ге|дегі)?)(?=\s|[?!.,]|$)/gi;
const WORLD = /^(?:(?:во?|на|по) )?(?:(?:весь|всем|всего|всему) (?:мир|мире|мира|миру)|вся планета|всей планет[еы]|(?:in |over |all over |around )?the (?:whole )?(?:world|planet|earth)|worldwide|бүкіл әлем(?:де|ді)?|бүкіл планета)$/;
/** A question about the data or a wish to talk is for those who come next. */
const OTHER = /(?:^|\s)(?:где|куда|кто|что|чем|чего|сколько|почему|зачем|когда|как|какой|какая|какое|какие|каков\S*|чей|не|нет|если|бы|можно|нужно|стоит|самый|самая|самое|самые|where|who|what|which|why|when|how|not|if|should|can|could|would|do|does|did|is|are|the most|қайда|қайсы|кім|не|неге|қашан|қанша|қандай|қалай|қай|ең|емес|болады|керек|ма|ме|ба|бе|па|пе)(?=\s|$)/i;
/** Which is more: to be reckoned, not shown. */
const MORE_THAN = /(?:холоднее|теплее|жарче|colder|warmer|hotter|cooler|суығырақ|жылырақ|ыстығырақ|(?:^|\s)сам(?:ый|ая|ое|ые)\s|the most|(?:^|\s)ең\s)/i;
/** Whoever says so asks for something new and not for more of the same. */
const ANEW = /(?:^|\s)(?:давай|покаж\S*|показ\S*|лети\S*|полет\S*|слета\S*|откро\S*|найди\S*|хочу|show|fly|take|go|open|find|көрсет\S*|ұш\S*|аш\S*|тап\S*)(?=\s|$)/i;
/** What is said of a place and is not a name of one: "а холоднее?", "а опасно?", "расскажи". */
const NOT_NAME = /^(?:холодн|тепл|жарк|опасн|безопасн|больше|меньше|лучш|хуже|красив|дорог|дешев|далек|близк|быстр|медлен|расска|напиш|скаж|объясн|почит|спасиб|привет|хорош|круто|понятн|стоп|хватит|люд|народ|cold|warm|hot|danger|safe|bigger|smaller|better|worse|tell|write|thank|hello|stop|good|great|people|суық|жылы|ыстық|қауіп|рақмет|айт|жаз|тоқта|адам)/i;

/** Names of places in a remainder; `null` when there is something else in it. */
function namesIn(rest: string): string[] | null {
  if (!rest.trim() || OTHER.test(plain(rest))) return null;
  const parts = rest.replace(/[?!."«»“”]+/g, ' ').split(/\s*[,;]\s*|\s+(?:и|және|and|&)\s+|\s+(?:мен|бен|пен)\s+/i).map((s) => s.trim()).filter(Boolean);
  const names = parts.flatMap((s) => guess(s)?.places ?? []);
  const good = names.length === parts.length && names.length <= MOST && names.every((n) => n.split(/\s+/).length <= 4 && !/\d/.test(n) && !n.split(/\s+/).some((w) => NOT_NAME.test(w)));
  return good && names.length ? names : null;
}

/** Of several words the last one that stood on the screen. */
const shown = (last: Turn): Place | null => last.places.at(-1) ?? [...last.stops].reverse().find((s) => s.place)?.place ?? null;

const COMPARE: readonly RegExp[] = [
  /^(?:(?:а|ну|теперь|давай)\s+)*сравни(?:ть|м|те)?(?:\s+(?:это|его|е[её]|их|вс[её] это|эт[оу][тй]? (?:город|страну|место)))?\s+со?\s+(.+)$/i,
  /^(?:(?:and|now|then)\s+)*compare(?:\s+(?:it|this|that|them|this place|this city))?\s+(?:with|to|against)\s+(.+)$/i,
  /^(?:(?:енді|ал)\s+)*(?:(?:мұны|оны|осыны|бұл жерді|осы жерді)\s+)?(\S+(?:\s\S+)?)(?:мен|бен|пен|\s(?:мен|бен|пен))\s+салыстыр\S*$/i,
];
const ADD: readonly RegExp[] = [
  /^(?:(?:а|и|ну|теперь|давай)\s+)*(?:добавь(?:те)?|добавить|прибавь|плюс|ещ[её])\s+(?:(?:к (?:ним|этому|нему|ней)|туда|сюда|ещ[её]|и|на карту|в показ)\s+)*(.+)$/i,
  /^(?:(?:and|now|then|please)\s+)*(?:add|plus)\s+(.+?)(?:\s+(?:to (?:it|them|this|the show|the tour|the list)|please))?$/i,
  /^(?:(?:енді|тағы|оған|оларға)\s+)*(.+?)\s+(?:қос|қосшы|қосыңыз|қосыңызшы)$/i,
];
const FROM = /^(?:из|от|from|с)\s+(.+)$/i;

/** Reads what goes on from the last request, without the network. `null`: this is something else. */
export function readTalk(text: string, last: Turn | null): Talk | null {
  const low = plain(text);
  if (!low) return null;
  if (AGAIN.test(low)) return { do: 'again' };
  if (NEXT.test(low)) return { do: 'next' };
  if (PREVIOUS.test(low)) return { do: 'back' };
  if (ON.test(low)) return { do: 'on' };
  const move = readMove(low) ?? readLight(low);
  if (move) return move;

  // "Paris at night": the time is taken out, and the rest is read by itself.
  const lit = WITH_LIGHT.find(([, r]) => r.test(text));
  if (lit) {
    const rest = text.replace(lit[1], ' ').trim();
    const what = readMeaning(rest, last);
    if (what?.do === 'plan') return { ...what, light: lit[0] };
    const names = namesIn(rest);
    const topic = topicOf(rest);
    const simple = names?.length === 1 ? { do: topic ? 'show' : 'fly', places: names, topic } as const : null;
    return simple ? { do: 'plan', plan: simple, known: [], light: lit[0] } : null;
  }
  return readMeaning(text, last);
}

function readMeaning(text: string, last: Turn | null): Talk | null {
  const said = text.replace(/[\s?!.]+$/, '').replace(/\s+/g, ' ').trim();
  const { places, plan } = last ?? { places: [], plan: null };
  const names = places.map((p) => p.name);
  const same = (topic: Topic): Talk => ({ do: 'plan', plan: { do: plan!.do === 'compare' ? 'compare' : 'show', places: names, topic }, known: [...places] });

  const versus = COMPARE.map((r) => r.exec(said)?.[1]).find((x) => x);
  // "Compare the weather with Rome" and "Астананы Алматымен салыстыр" name both already.
  if (versus && !/^\S+(?:ны|ні|ды|ді|ты|ті)\s\S/i.test(versus)) {
    const more = namesIn(versus);
    if (more) {
      if (!last || !shown(last)) return { do: 'lost', why: 'withWhat' };
      const first = (places.length ? places : [shown(last)!]).slice(0, MOST - more.length);
      return { do: 'plan', plan: { do: 'compare', places: [...first.map((p) => p.name), ...more], topic: topicOf(versus) ?? plan!.topic }, known: [...first] };
    }
  }

  const added = last && ADD.map((r) => r.exec(said)?.[1]).find((x) => x);
  if (added) {
    const [topic, more] = [topicOf(added), namesIn(added)];
    if (more) {
      const first = places.slice(0, MOST - more.length);
      const all = [...first.map((p) => p.name), ...more];
      return { do: 'plan', plan: { do: plan!.do === 'compare' || plan!.do === 'route' ? plan!.do : all.length > 1 ? 'tour' : 'fly', places: all, topic: topic ?? plan!.topic }, known: [...first] };
    }
    if (topic) return same(topic);
  }

  const simple = guess(said);
  if (simple?.do === 'report' && !simple.places.length) {
    const about = last && shown(last);
    return { do: 'plan', plan: { do: 'report', places: about ? [about.name] : [], topic: null }, known: about ? [about] : [] };
  }

  const there = said.search(THERE) >= 0;
  const bare = said.replace(LEAD, '').replace(TAIL, '').replace(THERE, ' ').replace(/\s+/g, ' ').trim();
  const leads = bare !== said;
  if (!leads || MORE_THAN.test(bare)) return null;
  const topic = topicOf(bare);
  const named = guess(bare)?.places ?? [];
  if (topic && !named.length) {
    if (last && places.length) return same(topic);
    if (!there) return last ? { do: 'plan', plan: { do: 'show', places: [], topic }, known: [] } : null;
    const place = last && shown(last);
    return place ? { do: 'plan', plan: { do: 'show', places: [place.name], topic }, known: [place] } : { do: 'lost', why: 'where' };
  }
  if (WORLD.test(plain(bare))) return plan?.topic ? { do: 'plan', plan: { do: 'show', places: [], topic: plan.topic }, known: [] } : { do: 'move', moves: [{ to: 'world' }], far: 1 };
  if (there) {
    // "Fly there". What else is asked of a place is a question.
    if (topic || named.length || !guess(`${bare} X1`)?.places.every((p) => p === 'X1') || OTHER.test(plain(bare))) return null;
    const place = last && shown(last);
    return place ? { do: 'plan', plan: { do: 'fly', places: [place.name], topic: null }, known: [place] } : { do: 'lost', why: 'where' };
  }
  // With a topic of its own it needs nothing from before.
  if (!last || topic || ANEW.test(bare)) return null;
  const from = plan!.do === 'route' ? FROM.exec(bare)?.[1] : undefined;
  const more = namesIn(from ?? bare);
  if (!more) return null;
  if (plan!.do === 'route' && places.length > 1 && more.length === 1) {
    const end = places.at(-1)!;
    return from ? { do: 'plan', plan: { ...plan!, places: [more[0]!, end.name] }, known: [undefined, end] } : { do: 'plan', plan: { ...plan!, places: [names[0]!, more[0]!] }, known: [places[0]] };
  }
  if (plan!.do === 'compare' && places.length > 1 && more.length === 1) return { do: 'plan', plan: { ...plan!, places: [names[0]!, more[0]!] }, known: [places[0]] };
  return { do: 'plan', plan: { do: plan!.do === 'report' ? 'report' : more.length > 1 ? 'tour' : plan!.topic ? 'show' : 'fly', places: more, topic: plan!.topic }, known: [] };
}

/** "Closer", "and at night?", "what about Rome?": what goes on from the last request. */
export const readDialogue: Reader = (text, _lang, last) => {
  const t = readTalk(text, last);
  if (!t) return null;
  return async (d: Doing) => {
    if (t.do === 'move') return d.move(t.moves, t.far);
    if (t.do === 'light') return d.light(t.light);
    if (t.do === 'plan') return d.run(t.plan, t.known, t.light);
    if (t.do === 'lost') return d.say(t.why);
    return t.do === 'again' ? d.again() : d.go(t.do);
  };
};
