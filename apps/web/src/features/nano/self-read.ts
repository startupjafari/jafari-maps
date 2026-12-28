import type { Language } from '@jafari/maps';
import { ordersOf } from './self-parts';
import { bases, fold, ownOf, type OwnRole, roleOfName, spot } from './names';

/*
 * Requests to Jafari Nano about itself: what it remembers, what is switched on, what was done last and why it has said so. Only phrases that
 * say this and nothing else are taken; a word that is left over gives the request to the others.
 */

export type SelfAsk =
  | { do: 'keep'; name: string; /** An address or a name that was said; `null`: what is on the screen. */ what: string | null }
  | { do: 'forget'; name: string }
  | { do: 'memory' | 'why' | 'undo' | 'commands' }
  /** Without a name it is the middle of the map. */
  | { do: 'offline'; place?: string }
  /** The way to a place that is remembered, or that is not yet. */
  | { do: 'way'; to: string }
  | { do: 'nowhere'; role: OwnRole }
  | { do: 'switch'; list: Switch[] }
  | { do: 'many'; list: string[] }
  | { do: 'command'; name: string }
  | { do: 'teach'; name: string; list: string[] };
export interface Switch {
  on: boolean;
  /** Words that name it, without the order itself. */
  what: string;
}

const tidy = (s: string) => s.replace(/\s+/g, ' ').replace(/^[\s,.!?:;«»"“”'—–-]+|[\s,.!?:;«»"“”'—–-]+$/g, '').trim();
const polite = (s: string) =>
  tidy(s.replace(/(?:^|(?<=[\s,]))(?:пожалуйста|плиз|please|өтінемін|jafari|nano|джафари|нано)(?=[\s,.!?]|$)/gi, ' ')).replace(/^(?:(?:а|ну|и|ок|окей|слушай|давай|can you|could you|ok|okay|hey|now|теперь|енді)[\s,]+)+/i, '');

// ------------------------------------------------------------------ memory --

const HERE = "(?:это место|эту точку|эту локацию|этот адрес|это|здесь|тут|текущее место|место на экране|this place|this point|this spot|this location|this|here|осы жерді|мына жерді|осы орынды|осы нүктені|бұл жерді|осыны|мұны)";
const KEEP_RU = new RegExp(`^(?:запомни(?:те)?|сохрани(?:те)?|отметь(?:те)?|назови(?:те)?)\\s+(?:(${HERE})|(.+?))\\s+(?:как|под именем|под названием)\\s+(.+)$`, 'i');
const KEEP_RU_CALL = new RegExp(`^(?:назови(?:те)?|подпиши(?:те)?)\\s+(${HERE})\\s+(.+)$`, 'i');
const KEEP_EN = new RegExp(`^(?:remember|save|keep|mark|store)\\s+(?:(${HERE})|(.+?))\\s+as\\s+(?:my\\s+|the\\s+)?(.+)$`, 'i');
const KEEP_EN_CALL = new RegExp(`^(?:call|name)\\s+(${HERE})\\s+(.+)$`, 'i');
const KEEP_KK = new RegExp(`^(?:(${HERE})|(.+?(?:ны|ні|ды|ді|ты|ті)))\\s+(.+?)\\s+(?:деп|ретінде)\\s+(?:сақта|есте сақта|есіңе сақта|жаттап ал|белгіле|ата)\\S*(?:\\s+(?:қой|ал))?$`, 'i');
/** "Мой дом — Абая 10", "мой офис здесь", "my home is at Abay 10". */
const MINE = /^(?:мо[йяе]|my|менің)\s+(\S+)\s*(?:(?:—|–|-|:|is at|is|это|находится(?:\s+по адресу)?|на|по адресу)\s*)+(.+)$/i;
/** A screen, a request or a file is saved elsewhere. */
const NOT_PLACE = /(?:^|\s)(?:pdf|пдф|картинк\S*|видео|ролик\S*|фильм\S*|файл\S*|csv|excel|xlsx|таблиц\S*|скриншот\S*|снимок|изображение|image|picture|video|file|table|sheet|кесте\S*|сурет\S*|бейне\S*|команд\S*|command|пәрмен\S*|просьб\S*|request)(?:\s|$)/i;
const nameOf = (s: string) => {
  const n = tidy(s).replace(/^(?:мой|моя|моё|мое|мои|my|the|менің)\s+/i, '');
  return n && n[0]!.toUpperCase() + n.slice(1);
};
function readKeep(text: string): SelfAsk | null {
  if (NOT_PLACE.test(text)) return null;
  const m = KEEP_RU.exec(text) ?? KEEP_EN.exec(text) ?? KEEP_KK.exec(text);
  const call = m ? null : (KEEP_RU_CALL.exec(text) ?? KEEP_EN_CALL.exec(text));
  if (m || call) {
    const name = nameOf(m ? m[3]! : call![2]!);
    if (!name || name.length > 60) return null;
    const what = m?.[2] ? tidy(m[2]) : null;
    return { do: 'keep', name, what };
  }
  const own = MINE.exec(text);
  if (!own || !roleOfName(own[1]!) || /\?/.test(text)) return null;
  const what = tidy(own[2]!);
  return !what ? null : { do: 'keep', name: nameOf(own[1]!), what: new RegExp(`^${HERE}$`, 'i').test(what) ? null : what };
}

const FORGET = /^(?:забудь(?:те)?(?:\s+про)?|forget(?:\s+about)?|удали(?:те)?\s+(?:место|точку)|delete\s+(?:the\s+)?place)\s+(?:место\s+|точку\s+|the\s+place\s+)?(.+)$/i;
const FORGET_KK = /^(.+?)\s+(?:ұмыт|орнын жой|орнын өшір)\S*$/i;
function readForget(text: string): SelfAsk | null {
  const m = FORGET.exec(text) ?? FORGET_KK.exec(text);
  if (!m) return null;
  const said = tidy(m[1]!);
  // "Forget about Paris, show Rome" is said of a request and not of the memory.
  const place = spot(said).find((p) => p.of.own) ?? spot(`до ${said}`).find((p) => p.of.own);
  const role = roleOfName(said);
  const explicit = /место|точку|place|орнын/i.test(text);
  if (!place && !role && !explicit) return null;
  return { do: 'forget', name: place?.name ?? nameOf(said) };
}

const MEMORY = /^(?:(?:какие|что за)\s+места\s+(?:ты\s+)?(?:помнишь|запомнил\S*|знаешь)|что\s+ты\s+(?:помнишь|запомнил\S*)|покажи\s+(?:что\s+(?:ты\s+)?(?:помнишь|запомнил\S*)|запомненные\s+места)|запомненные\s+места|(?:what|which places)\s+do\s+you\s+remember|(?:show\s+)?remembered\s+places|не\s+есіңде|қандай\s+жерлерді\s+(?:білесің|есіңде)\S*|есте\s+сақталған\s+(?:жерлер|орындар)\S*)$/i;

// --------------------------------------------------------- the way that is short --

const WAY = /^(?:(?:покажи|построй|проложи|найди|открой|show|build|find|give)\s+)?(?:(?:мне|me)\s+)?(?:(?:самый\s+)?(?:короткий|быстрый|лучший)\s+|(?:the\s+)?(?:best|shortest|fastest)\s+|a\s+|the\s+)?(?:маршрут|дорог[ау]|путь|как\s+(?:доехать|добраться|проехать|попасть)|route|way|directions|how\s+(?:do\s+i|to)\s+get)\s+(.+)$/i;
const WAY_GO = /^(?:поехали|едем|вези(?:\s+меня)?|отвези(?:\s+меня)?|веди(?:\s+меня)?|take\s+me|drive\s+me|navigate|апар|кеттік)\s+(.+)$/i;
const WAY_KK = /^(.+?)\s+(?:(?:дейін(?:гі)?|баратын)\s+)?(?:жол|маршрут|бағыт)\S*(?:\s+(?:көрсет|сал|тап|құр)\S*)?$/i;
const NO_ENDS = /^(?:до|к|ко|в|на|to|the|my|моего|моему|мой|менің)$/i;
function readWay(text: string): SelfAsk | null {
  const m = WAY.exec(text) ?? WAY_GO.exec(text) ?? WAY_KK.exec(text);
  if (!m) return null;
  const said = tidy(m[1]!);
  const rest = said.split(' ').filter((w) => !NO_ENDS.test(w));
  const own = spot(said).filter((p) => p.of.own);
  if (own.length === 1 && !tidy(`${said.slice(0, own[0]!.start)} ${said.slice(own[0]!.end)}`).split(' ').some((w) => w && !NO_ENDS.test(w)) && own[0]!.role !== 'from') return { do: 'way', to: own[0]!.name };
  if (own.length || rest.length !== 1) return null;
  const role = roleOfName(rest[0]!);
  return role && !ownOf(role) ? { do: 'nowhere', role } : null;
}
/** "Погода дома", "лети домой" while no home is known: better said than looked for in the index. */
const HOMELESS = /^(?:(?:какая\s+)?(?:погода|температура)|(?:лети|полетели|полети|веди|вернись|перейди|летим)(?:\s+(?:к|ко|в|на))?|(?:fly|go|take me)(?:\s+to)?(?:\s+my)?|weather\s+at)\s+(домой|дома|дому|офисе?|склад[еу]?|home|office|warehouse|the warehouse|the office)$/i;
const HOMELESS_KK = /^(үйге|үйіме|кеңсеге|қоймаға|үйдегі|кеңседегі|қоймадағы)\s+(?:ұш|апар|бар|қайт|ауа райы)\S*$/i;

// ------------------------------------------------------------------- others --

const WHY = /^(?:(?:а\s+)?(?:почему|отчего)\s+(?:такой\s+ответ|ты\s+так\s+(?:решил|ответил|думаешь)|так(?:\s+(?:решил|ответил|получилось|вышло))?|именно\s+(?:так|это|он|она|они|эти|этот))|(?:а\s+)?(?:откуда|чьи)\s+(?:(?:эти|такие|это|ты\s+(?:это\s+)?(?:взял|знаешь))(?:\s+(?:данные|числа|цифры|сведения))?|данные|цифры|числа)|как\s+(?:ты\s+)?(?:это\s+)?(?:посчитал|считал|рассчитал|вычислил|узнал)\S*(?:\s+(?:это|их|его))?|как\s+это\s+посчитано|(?:на\s+чём|на\s+чем)\s+основан(?:о|\s+ответ)?|объясни\s+(?:ответ|расч[её]т)|why\s+(?:this\s+answer|(?:do\s+you\s+)?(?:say|think)\s+so|so|this|these|did\s+you\s+(?:say|choose)\s+\S+)|where\s+(?:is|are|does|do|did)\s+(?:this|these|the|that|you)\s*(?:data|numbers|figures)?\s*(?:come\s+from|from|get\s+(?:this|it|that))|how\s+did\s+you\s+(?:count|calculate|compute|know|get)(?:\s+(?:this|it|that))?|explain\s+(?:the\s+|this\s+|your\s+)?answer|неге\s+(?:бұлай|олай|осылай|осы\s+жауап|бұл\s+жауап)|(?:бұл\s+)?деректер\s+қайдан\S*|қайдан\s+(?:алдың|білдің)|(?:мұны\s+)?қалай\s+(?:есептедің|санадың|білдің)|жауапты\s+түсіндір\S*)$/i;
const UNDO = /^(?:отмени(?:ть|те)?|отмена|верни(?:те)?(?:\s+(?:как\s+было|обратно|назад))|сделай\s+как\s+было|как\s+было|undo|revert|take\s+(?:it|that)\s+back|put\s+it\s+back|болдырма(?:у)?|кері\s+қайтар\S*|қайтар(?:шы)?|бұрынғыдай\s+қыл\S*)(?:\s+(?:последнее(?:\s+действие)?|это|действие|изменени[ея]|всё|все|it|that|the\s+last(?:\s+(?:action|step|change))?|last|соңғы(?:сын|\s+әрекетті)?|әрекетті))?$/i;
const UNDO_KK = /^соңғы\s+(?:әрекетті|өзгерісті)\s+(?:болдырма(?:у)?|қайтар|жой)\S*$/i;
const COMMANDS = /^(?:(?:покажи\s+)?(?:наши\s+|мои\s+)?команды(?:\s+(?:компании|организации))?|какие\s+(?:есть\s+)?команды|(?:show\s+)?(?:our\s+|company\s+)?commands|(?:біздің\s+)?(?:компания\s+)?(?:пәрмендер|командалар)\S*(?:\s+көрсет)?)$/i;
/** "Download Almaty for work without a connection". */
const OFFLINE_AT =
  /^(?:(?:скачай|сохрани|загрузи)\s+(?:карту\s+)?(.{2,60}?)\s+(?:для\s+(?:работы|просмотра)\s+)?(?:без\s+(?:связи|интернета|сети)|офлайн|оффлайн)|(?:download|save)\s+(?:the\s+map\s+of\s+)?(.{2,60}?)\s+(?:for\s+)?offline(?:\s+use)?|(.{2,60}?)\s+(?:картасын\s+)?(?:офлайн|байланыссыз|интернетсіз)\s+(?:жүктеп\s+ал|жүкте|сақта)\S*)$/i;
const OFFLINE = /^(?:(?:скачай|сохрани|загрузи)\s+(?:карту|область|район|эту\s+область|этот\s+район)(?:\s+(?:для\s+работы\s+)?(?:без\s+(?:связи|интернета|сети)|офлайн|оффлайн))?|(?:карта|работа|карты)\s+(?:без\s+(?:связи|интернета|сети)|офлайн|оффлайн)|(?:офлайн|оффлайн)[\s-]карт[аы]|(?:download|save)\s+(?:the\s+|this\s+)?(?:map|area)(?:\s+(?:for\s+)?offline)?|offline\s+maps?|(?:картаны|аймақты)\s+(?:жүктеп\s+ал|жүкте|сақта)\S*|(?:офлайн|интернетсіз|байланыссыз)\s+карта\S*)$/i;

/** "Запомни команду «утренний обход»: погода в Астане; пожары рядом; спутники". */
const TEACH = /^(?:запомни|создай|добавь|сохрани|new|create|add|save|жаңа|қос)\s+(?:команду|команда|command|пәрмен|команданы)\s+[«"“]?(.+?)[»"”]?\s*[:—–-]\s+(.+)$/i;

// ----------------------------------------------------------------- switches --

const ON = /^(?:включи(?:те|ть)?|подключи|добавь|активируй|верни|(?:turn|switch)\s+on|enable|add)\s+|\s+(?:қос|іске\s+қос|қосып\s+(?:бер|қой))(?:шы|ші|ыңыз)?$/i;
const ON_EN = /^(?:turn|switch)\s+(.+?)\s+on$/i;
const OFF = /^(?:выключи(?:те|ть)?|отключи(?:те|ть)?|убери(?:те)?|убрать|скрой|спрячь|погаси|(?:turn|switch)\s+off|disable|hide|remove)\s+|\s+(?:өшір|сөндір|алып\s+таста|жасыр)(?:ші|шы|іңіз)?$/i;
const OFF_EN = /^(?:turn|switch)\s+(.+?)\s+off$/i;
/** Things of the program itself: they are switched to, and a verb is not needed. */
const THEME = /^(?:(?:включи|сделай|поставь|переключи(?:сь)?(?:\s+на)?|смени\s+на|use|set|switch\s+to|turn\s+on|make\s+it)\s+)?(?:the\s+)?(?:(?:стиль|вид)\s+)?(т[её]мн(?:ая|ую|ый)|ночн(?:ая|ую|ой)|светл(?:ая|ую|ый)|дневн(?:ая|ую|ой)|системн(?:ая|ую)|спутник(?:овый|овая|овую)?|тактическ(?:ая|ую|ий)|рельеф(?:ная|ную|ный)?|монохром(?:ная|ную|ный)?|ч[её]рно-бел(?:ая|ую|ый)|dark|night|light|day|system|satellite|tactical|terrain|mono(?:chrome)?|күңгірт|қараңғы|түнгі|ашық|жарық|күндізгі|жүйелік|жерсерік|тактикалық|жер бедері|бір түсті)(?:\s+(?:тем[ау]|вид|стиль|режим|карт[ау]|theme|mode|style|view|map|тақырып\S*|режим\S*|стиль\S*|көрініс\S*|карта\S*))?(?:\s+(?:қос|қой|ауыс|таңда)\S*)?$/i;
/** Alone these are also kinds of places and data: a word of the look must stand beside them. */
const NEEDS_LOOK = /^(?:спутник|satellite|terrain|рельеф|жерсерік|day|night|light|system|жарық|ашық|жер бедері)$/i;
const TONGUE = /^(?:(?:переключи(?:сь)?|перейди|говори|давай|сделай|switch|change|speak)\s+)?(?:(?:язык|the\s+language|language|тілді|тіл)\s+)?(?:(?:на|to|in|into)\s+)?(казахск(?:ий|ом)|русск(?:ий|ом)|английск(?:ий|ом)|қазақ(?:ша|\s+тіл\S*)|орыс(?:ша|\s+тіл\S*)|ағылшын(?:ша|\s+тіл\S*)|kazakh|russian|english)(?:\s+(?:язык\S*|language))?(?:\s+(?:сөйле|ауыс|қой)\S*)?$/i;
export const styleOf = (word: string): 'midnight' | 'light' | 'system' | 'satellite' | 'tactical' | 'terrain' | 'mono' | null => {
  const w = word.toLowerCase().replace(/ё/g, 'е');
  return /^(?:темн|ночн|dark|night|күңгірт|қараңғы|түнгі)/.test(w) ? 'midnight' : /^(?:светл|дневн|light|day|ашық|жарық|күндізгі)/.test(w) ? 'light' : /^(?:систем|system|жүйе)/.test(w) ? 'system' : /^(?:спутник|satellite|жерсерік)/.test(w) ? 'satellite' : /^(?:тактич|tactical|тактика)/.test(w) ? 'tactical' : /^(?:рельеф|terrain|жер бедері)/.test(w) ? 'terrain' : /^(?:моно|черно|mono|бір түсті)/.test(w) ? 'mono' : null;
};
export const tongueOf = (word: string): Language | null => (/^(?:казах|қазақ|kazakh)/i.test(word) ? 'kk' : /^(?:русск|орыс|russian)/i.test(word) ? 'ru' : /^(?:англ|ағылш|english)/i.test(word) ? 'en' : null);
/** What a phrase of the look or the language asks for. */
export function lookOf(text: string): { style: NonNullable<ReturnType<typeof styleOf>> } | { language: Language } | null {
  const said = polite(text);
  const tongue = TONGUE.exec(said);
  // A bare "English" is a word like any other; "на английском" is an order.
  if (tongue && said.toLowerCase() !== tongue[1]!.toLowerCase().replace(/ом$/, 'ий')) return { language: tongueOf(tongue[1]!)! };
  if (tongue && /ша$/i.test(said)) return { language: tongueOf(tongue[1]!)! };
  const look = THEME.exec(said);
  const style = look && styleOf(look[1]!);
  return style && !(NEEDS_LOOK.test(said) || (NEEDS_LOOK.test(look[1]!) && tidy(said.slice(said.toLowerCase().indexOf(look[1]!.toLowerCase()) + look[1]!.length)) === '')) ? { style } : null;
}

const LAYER_WORD = /(?:^|\s)(?:сло[йяиюе]\S*|слоев|слоёв|layers?|қабат\S*|қабаттар\S*|на\s+карте|с\s+карты|on\s+the\s+map|from\s+the\s+map|картадан|картада)(?=\s|$)/gi;
/** An order to one thing: "включи аэропорты", "әуежайларды қос". `null`: not an order of this kind. */
function orderOf(part: string, before: boolean | null): Switch | null {
  const said = polite(part);
  if (lookOf(said)) return { on: true, what: said };
  const en = ON_EN.exec(said) ?? OFF_EN.exec(said);
  const on = en ? /on$/i.test(said) : ON.test(said) ? true : OFF.test(said) ? false : before;
  if (on === null) return null;
  const what = tidy((en ? en[1]! : said.replace(ON, ' ').replace(OFF, ' ')).replace(LAYER_WORD, ' '));
  if (!what && !LAYER_WORD.test(said)) return null;
  LAYER_WORD.lastIndex = 0;
  // "Remove them", "add Cusco" go on from the last show.
  if (/(?:^|\s)(?:музык|песн|свет(?!л)|телевиз|музыка|music|song|the lights?$)/i.test(what)) return null;
  if (/^(?:это|их|его|е[её]|всё это|them|it|this|that|оны|оларды)$/i.test(what) || (/^(?:добавь|add|верни)\s/i.test(said) && /(?:^|\s)\p{Lu}/u.test(what))) return null;
  // Where a place is named, it is a show there and not a switch.
  return what.split(' ').length > 6 || spot(what).length || /\?/.test(part) ? null : { on, what: what || 'all' };
}
function readSwitch(text: string): SelfAsk | null {
  const list: Switch[] = [];
  let on: boolean | null = null;
  // "Включи аэропорты и порты, выключи облака": a part without a verb goes on with the last one.
  for (const part of text.split(/\s*[,;]\s*|\s+(?:и|а|and|және|мен|бен|пен)\s+(?=\S)/i)) {
    if (!tidy(part)) continue;
    const one = orderOf(part, on);
    if (!one) return null;
    list.push(one);
    on = lookOf(part) ? on : one.on;
  }
  // In Kazakh the verb is at the end: "әуежайлар мен порттарды қос".
  if (!list.length || list.length > 8) return null;
  return { do: 'switch', list };
}
/** "Әуежайлар мен порттарды қос": the verb of the last part is that of all. */
function readSwitchKk(text: string): SelfAsk | null {
  const parts = text.split(/\s*,\s*|\s+(?:мен|бен|пен|және)\s+/i);
  if (parts.length < 2 || parts.length > 8) return null;
  const last = orderOf(parts.at(-1)!, null);
  if (!last || parts.slice(0, -1).some((p) => ON.test(p) || OFF.test(p) || spot(p).length || p.split(' ').length > 3)) return null;
  return { do: 'switch', list: [...parts.slice(0, -1).map((what) => ({ on: last.on, what: tidy(what) })), last] };
}

// ------------------------------------------------------------------ all of it --

/** Names of the commands of the organization, as they were loaded. */
let commands: readonly string[] = [];
export const knowCommands = (names: readonly string[]) => void (commands = names);
const RUN = /^(?:(?:выполни|запусти|сделай|начни|run|start|do|execute)\s+)?(?:(?:команду|команда|command|the\s+command)\s+)?[«"“]?(.+?)[»"”]?(?:\s+(?:пәрменін|командасын)?\s*(?:орында|іске\s+қос|баста)\S*)?$/i;
const flat = (s: string) => fold(s).replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
const sameWords = (a: string, b: string) => {
  const [x, y] = [flat(a).split(' '), flat(b).split(' ')];
  return x.length === y.length && x.every((w, i) => w === y[i] || bases(w).some((v) => bases(y[i]!).includes(v) && v.length > 3));
};

/** `null`: it is not about Jafari Nano itself. */
export function readSelfAsk(said: string): SelfAsk | null {
  if (said.length > 1200) return null;
  const text = polite(said);
  if (!text) return null;
  const teach = TEACH.exec(text);
  if (teach) {
    const list = teach[2]!.split(/\s*[;\n]\s*|\s*,\s*(?:потом|затем|then|содан кейін)\s+/i).map(tidy).filter(Boolean);
    return list.length ? { do: 'teach', name: tidy(teach[1]!), list: list.slice(0, 12) } : null;
  }
  const bare = RUN.exec(text)?.[1];
  const command = commands.find((c) => sameWords(c, text) || (bare && sameWords(c, bare)));
  if (command) return { do: 'command', name: command };
  if (WHY.test(text)) return { do: 'why' };
  if (UNDO.test(text) || UNDO_KK.test(text)) return { do: 'undo' };
  if (MEMORY.test(text)) return { do: 'memory' };
  if (COMMANDS.test(text)) return { do: 'commands' };
  if (OFFLINE.test(text)) return { do: 'offline' };
  const area = OFFLINE_AT.exec(text)?.slice(1).find(Boolean);
  if (area) return { do: 'offline', place: area };
  const many = ordersOf(text);
  if (many) return { do: 'many', list: many };
  const other = readKeep(text) ?? readForget(text) ?? readWay(text);
  if (other) return other;
  const lost = HOMELESS.exec(text) ?? HOMELESS_KK.exec(text);
  const role = lost && roleOfName(lost[1]!.replace(/^the\s+/i, '').replace(/^үйдегі$/i, 'үй').replace(/^кеңседегі$/i, 'кеңсе').replace(/^қоймадағы$/i, 'қойма'));
  if (role && !ownOf(role)) return { do: 'nowhere', role };
  return readSwitch(text) ?? readSwitchKk(text);
}
