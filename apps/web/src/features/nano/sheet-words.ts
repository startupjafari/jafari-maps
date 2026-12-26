import { type Table } from './own-table';
import { ENTITY, sameName, STOP, tokens } from './own-ask';

/** What a request wants of the files and the places of the user. */
export type SheetAsk =
  | { do: 'check'; of: 'all' | 'twins' | 'blank' | 'outside' }
  | { do: 'join' | 'diff'; by: string | null }
  | { do: 'back' | 'locate' | 'photo' | 'letter' }
  | { do: 'add'; name: string; where: string | null }
  | { do: 'rename'; from: string; to: string }
  | { do: 'remove'; name: string }
  | { do: 'attach'; to: string | null }
  | { do: 'search'; words: string }
  | { do: 'docs' };

const B = '(?<![\\p{L}\\p{N}])';
const E = '(?![\\p{L}\\p{N}])';
const re = (s: string) => new RegExp(`${B}(?:${s})`, 'iu');
const FILE = re(`таблиц|файл|кесте|списк|столбц|exce?l${E}|csv${E}|table${E}|files?${E}|spreadsheet|sheets?${E}|dataset${E}`);
const MINE = re(`мои данные|моих данных|в данных|деректер(?:ді|імді)|my data${E}`);
const CHECK = re('провер(?:ь|ить|ка)|найди ошибк|есть ли ошибк|какие ошибк|ошибки в|тексер|қателер|check|validate|find (?:the )?(?:errors|mistakes)|(?:any )?errors in');
const TWINS = re(`дубл(?:и|ей|ика|ь)|повторяющиеся|повторы|қайталан(?:атын|ған)|duplicates?${E}`);
const BLANK = re(`пуст(?:ые|ых) (?:мест|ячейк|ячеек|пол|значен)|незаполнен|бос (?:ұяшық|жерлер|орындар)|empty cells|blank cells|missing values`);
const OUTSIDE = re('точк\\S* (?:не в той|в другой|за пределами|вне) стран|не в той стран|басқа елде(?:гі)? нүкте|points? (?:in the wrong country|outside)|wrong country');
const TWO = '(?:(?:две|обе|эти|мои|2|екі|two|both|the|these|my|два|оба)\\s+)*';
const JOIN = re(`(?:соедини|объедини|слей|склей|свяжи)(?:те)? ${TWO}(?:таблиц|файл)|(?:кесте|файл)\\S* (?:\\S+ бойынша )?(?:біріктір|қос(?:ып|ыңыз)?${E})|(?:join|merge|combine) ${TWO}(?:tables|files|spreadsheets|sheets)`);
const DIFF = re(`сравни(?:те)? ${TWO}(?:верси|таблиц|файл)|что (?:изменилось|поменялось|нового) в (?:таблиц|файл)|(?:чем отличаются|разница между) ${TWO}(?:таблиц|файл|верси)|(?:кесте|файл)\\S* (?:екі )?(?:нұсқа\\S* )?салыстыр|нұсқа\\S* салыстыр|(?:кесте|файл)де не өзгерді|compare ${TWO}(?:versions|tables|files|spreadsheets)|what(?:'s| has| is)? changed in the (?:table|file)|difference between ${TWO}(?:tables|files|versions)`);
const BACK = re(`верни(?:те)? (?:прежнюю |исходную |первую |мою )?таблиц|(?:бастапқы|алдыңғы) кестені қайтар|(?:bring|give) back the (?:original |first )?table|restore the table`);
const LOCATE = re(`(?:найди|расставь|поставь|отметь|нанеси|размести)(?:те)? (?:все |мои |эти |на карт\\S* )?адреса|мекенжай\\S* (?:картадан |картаға )?(?:тап|қой|орналастыр|белгіле)|(?:find|locate|geocode|place|put) (?:all |my |the |these )*addresses`);
const PHOTO = re('(?:где|откуда) (?:это |было |был |эта |этот )*(?:снят|сделан)\\S*(?: \\S+)? (?:фото|снимок|фотографи)|(?:где|откуда) (?:это |эта )?(?:фото|фотографи)|(?:место|место съ[её]мки) по фото|по фото(?:графии)? (?:определи|найди|покажи) (?:место|где)|(?:сурет|фото)\\S* қайда түсірілген|(?:сурет|фото)\\S* бойынша (?:орын|жер)|where (?:was|were) (?:this |the |these |my )?(?:photo|picture)s? taken|place (?:of|from) (?:this |the |a |my )?photo');
const LETTER = re('(?:найди|возьми|достань|вытащи|покажи)(?:те)? адреса (?:из|в) (?:письм|документ|текст|pdf|word)|адреса из (?:письма|документа|текста|pdf|word)|(?:хат|құжат|мәтін)\\S* мекенжай|addresses (?:in|from|out of) (?:the |a |this |my )?(?:letter|mail|email|document|text|pdf)');
const ATTACH = re(`(?:прикрепи|привяжи|приложи|присоедини)(?:те)? (?:\\S+ ){0,2}?(?:документ|файл|договор|pdf)|(?:құжат|файл)\\S* (?:\\S+ ){0,4}(?:тірке|бекіт)|attach (?:a |the |this |my )?(?:document|file|contract|pdf)`);
const DOCS = re(`(?:мои|все|список|покажи|какие) (?:\\S+ )?документ(?:ы|ов)${E}|(?:менің )?құжаттар(?:ым|ды)?(?: көрсет| тізімі)?\\s*$|(?:my|all|show|list)(?: me)?(?: the| my)? documents${E}`);
const IN_DOCS = '(?:в|во|по) (?:(?:моих|всех|этих|моим|всем) )?документ(?:ах|ам|е|у)|құжаттар(?:ым)?(?:дан|да|дың ішінен|ымнан)|(?:in|through|of) (?:my |all |the |these )*documents?|(?<=search )(?:my |all |the |these )*documents';
const SEARCH = re(`(?:найди|ищи|поищи|что|где|есть ли|покажи|сказано|написано|тап|ізде|не жазылған|бар ма|find|search|look|what|where|is there)${E}`);

const QUOTED = /[«"“„']([^»"”“']{1,120})[»"”“']/gu;
const quoted = (s: string) => [...s.matchAll(QUOTED)].map((m) => m[1]!.trim());
const POINT_RU = 'точк[уие]|мест[оау]|метк[уие]|филиалу?|объекту?|магазину?|офису?|складу?|строк[уие]|запись|адресу?';
/** Words that are never a part of a name themselves. */
const BARE = '(?:the )?(?:точк[уие]|мест[оау]|метк[уие]|строк[уие]|запись|point|place|mark|marker|row|record)';
const POINT = `(?:(?:мою|мой|моё|новую|новый|новое|the|my|a|an|new|жаңа) )?(?:${POINT_RU}|point|place|mark|marker|branch|office|store|shop|warehouse|row|record)`;
const POINT_KK = 'нүкте(?:сін|ні)?|орын(?:ды|ын)?|филиал(?:ын|ды)?|дүкен(?:ін|ді)?|қойма(?:сын|ны)?|кеңсе(?:сін|ні)?|жол(?:ын|ды)?|белгі(?:сін|ні)?';
/** Things of the map that are taken away or added by others. */
const OTHERS = re('слой|слои|слоя|маршрут|остановк|истори|видео|фильм|запис(?:и|ей)|наблюден|сводк|отч[её]т|рейс|машин|звонок|разговор|уведомлен|сценари|панел|подпис|қабат|бағыт|бақылау|көлік|layer|route|stops?|history|video|watch|brief|report|vehicle|trip|script|панель|избранн|запрос|просьб|всё|все(?!\\p{L})|барлығын|everything|all(?!\\p{L})');

const trimmed = (s: string) => s.replace(/^[\s,;:—–-]+|[\s,;:.!?—–-]+$/g, '').trim();

/** Without the network and at once. `names`: whether something of the user is called so. */
export function readSheetAsk(text: string, has: { table: Table | null; before: boolean; names: (word: string) => boolean }): SheetAsk | null {
  const s = text.replace(/\s+/g, ' ').trim();
  const low = s.toLowerCase();
  const file = FILE.test(low) || MINE.test(low);

  if (JOIN.test(low) || DIFF.test(low)) {
    if (JOIN.test(low)) return { do: 'join', by: byOf(s) };
    // "сравни версии" is of a table only when there is one.
    if (file || has.table) return { do: 'diff', by: byOf(s) };
  }
  if (BACK.test(low)) return { do: 'back' };
  if (LETTER.test(low)) return { do: 'letter' };
  if (PHOTO.test(low)) return { do: 'photo' };
  if (LOCATE.test(low) && !/\d/.test(low)) return { do: 'locate' };
  if (ATTACH.test(low)) {
    const m = new RegExp(`${E}\\s(?:к|ко|на|to)\\s+(.+)$`, 'iu').exec(s) ?? /^(.+?)(?:ға|ге|қа|ке|на|не)\s+(?:құжат|файл)/iu.exec(s);
    const to = quoted(s)[0] ?? (m ? trimmed(m[1]!.replace(new RegExp(`^${POINT}\\s+`, 'iu'), '')) : '');
    return { do: 'attach', to: !to || /^(?:этому месту|этой точке|месту|точке|карте|this (?:place|point)|here|the map|осы жер|осы жерге)$/iu.test(to) ? null : to };
  }
  const inDocs = new RegExp(`${B}(?:${IN_DOCS})${E}`, 'iu').exec(s);
  if (inDocs && SEARCH.test(low)) {
    const words = quoted(s)[0] ?? trimmed((s.slice(0, inDocs.index) + ' ' + s.slice(inDocs.index + inDocs[0].length)).replace(new RegExp(`${B}(?:найди(?:те)?|ищи|поищи|что|где|есть ли|покажи|сказано|написано|говорится|слов[оа]|фраз[уа]|про|об?|упоминание|тап|ізде|не|жазылған|бар ма|туралы|сөзін|find|search|look|for|what|where|is|are|there|the|word|does|do|it|say|said|written|about|mention(?:s|ed)?|me|мне|пожалуйста|please)${E}`, 'giu'), ' ').replace(/\s+/g, ' '));
    return words.length > 1 ? { do: 'search', words } : { do: 'docs' };
  }
  if (DOCS.test(low) && !/отч|report|есеп/.test(low)) return { do: 'docs' };

  const edit = readEdit(s, low, has.names);
  if (edit) return edit;

  const of = TWINS.test(low) ? 'twins' : BLANK.test(low) ? 'blank' : OUTSIDE.test(low) ? 'outside' : null;
  if (of && (has.table || file)) return { do: 'check', of };
  if (CHECK.test(low) && (file || (has.table && /^(?:проверь|тексер|check)(?: е[её]| их| оны| it)?[.!]?$/.test(low)))) return { do: 'check', of: 'all' };
  return null;
}
/** "по коду", "код бойынша", "by code". */
function byOf(s: string): string | null {
  const m = /(?<!\p{L})(?:по|by|on)\s+(?:the\s+|столбцу\s+|колонке\s+|полю\s+|column\s+)?(.{2,40})$/iu.exec(s) ?? /([\p{L}\p{N}]+)\s+(?:бағаны\s+)?бойынша/iu.exec(s);
  return m ? trimmed(m[1]!.replace(/[«»"“”]/g, '')) || null : null;
}

function readEdit(s: string, low: string, known: (word: string) => boolean): SheetAsk | null {
  const q = quoted(s);
  /* Another name. */
  let m = /^(?:пожалуйста,? )?(?:переименуй(?:те)?|назови|rename)\s+(.+?)\s+(?:в|на|to|as)\s+(.+)$/iu.exec(s);
  if (m && (/^(?:переимен|rename)/iu.test(s) || q.length > 1)) {
    const strip = (x: string) => trimmed(x.replace(new RegExp(`^${BARE}\\s+`, 'iu'), '').replace(/[«»"“”„]/g, ''));
    const [from, to] = q.length > 1 ? q : [strip(m[1]!), strip(m[2]!)];
    if (from && to && !(OTHERS.test(m[1]!) && !known(from))) return { do: 'rename', from, to };
  }
  m = /^(.+?)\s+(?:атауын|атын|нүктесін)\s+(.+?)\s+(?:деп\s+)?(?:өзгерт|ауыстыр|ата|қой)/iu.exec(s);
  if (m) {
    const [from, to] = q.length > 1 ? q : [trimmed(m[1]!.replace(/(?:ның|нің|дың|дің|тың|тің)$/u, '').replace(/[«»"“”„]/g, '')), trimmed(m[2]!.replace(/\s+деп$/iu, '').replace(/(?:ға|ге|қа|ке)$/u, '').replace(/[«»"“”„]/g, ''))];
    if (from && to) return { do: 'rename', from, to };
  }

  /* One more. */
  m = new RegExp(`^(?:пожалуйста,? )?(?:добавь(?:те)?|поставь(?:те)?|создай(?:те)?|add|create|put)\\s+(?:${POINT})${E}\\s*(.*)$`, 'iu').exec(s);
  if (m && !/адрес(?:а|ов)/i.test(low.slice(0, 40)) && !OTHERS.test(m[1]!.slice(0, 20))) return added(m[1]!, q[0]);
  m = new RegExp(`^(.*?)\\s*(?:деген\\s+)?(?:жаңа\\s+)?(?:${POINT_KK})\\s+(?:қос|қой|жаса)(?:шы|ыңыз)?${E}(.*)$`, 'iu').exec(s);
  if (m && !OTHERS.test(m[1]!.slice(0, 20))) {
    // "Алматыда «Қойма» нүктесін қос"
    const name = q[0] ?? '';
    const rest = trimmed((name ? m[1]!.replace(/[«"“„][^»"”]*[»"”]/u, ' ') : '') + ' ' + m[2]!);
    return name ? { do: 'add', name, where: rest.replace(/(?:да|де|та|те)$/u, '') || null } : { do: 'add', name: trimmed(m[1]!), where: null };
  }

  /* One less. */
  m = /^(?:пожалуйста,? )?(?:удали(?:те)?|убери(?:те)?|сотри(?:те)?|delete|remove|erase)\s+(.+)$/iu.exec(s) ?? /^(.+?)\s+(?:жой|өшір|алып таста)(?:шы|ыңыз|іңіз)?[.!]?$/iu.exec(s);
  if (m) {
    const whole = m[1]!;
    const said = new RegExp(`^${POINT}${E}\\s*(.*)$`, 'iu').exec(whole) ?? new RegExp(`^(.*?)\\s+(?:${POINT_KK})$`, 'iu').exec(whole);
    const name = q[0] ?? trimmed((said?.[1] ?? whole).replace(/\s+(?:из таблицы|с карты|из моих мест|кестеден|картадан|from the (?:table|map))$/iu, ''));
    if (!name) return null;
    // A thing of the user by its own name, or a word that says it is one.
    if (known(name) || (said && !OTHERS.test(name))) return { do: 'remove', name };
  }
  return null;
}
/** "Склад, Алматы, Абая 10", "Склад в Алматы", "«Склад» по адресу Абая 10". */
function added(rest: string, quote: string | undefined): SheetAsk | null {
  const at = quote ? rest.replace(/[«"“„'][^»"”']*[»"”']/u, ' ') : rest;
  const m = /^(.*?)(?:\s*,\s*|\s+(?:по адресу|на улице|на проспекте|at|in|near|возле|около|в|во|на)\s+)(.+)$/iu.exec(at);
  const here = /(?<!\p{L})(?:здесь|тут|сюда|here|осы жер\S*|мұнда)(?!\p{L})/iu;
  const name = trimmed(quote ?? (m ? m[1]! : at.replace(here, '')));
  let where = trimmed((m ? m[2]! : quote ? at : '').replace(/^(?:по адресу|адрес:?|at|in)\s+/iu, ''));
  if (here.test(where)) where = '';
  return { do: 'add', name, where: where || null };
}

/** Whether one name is meant by the other: in any case, a part of it is enough when it is whole words. */
export function meant(word: string, name: string): 2 | 1 | 0 {
  const words = (s: string) => tokens(s).map((t) => t.w);
  const [a, b] = [words(word), words(name)];
  if (!a.length || !b.length) return 0;
  const alike = (x: string, y: string) => x === y || (!/\d/.test(x + y) && sameName(x, y));
  if (a.length === b.length && a.every((x, i) => alike(x, b[i]!))) return 2;
  const real = a.filter((x) => !STOP.has(x) && !ENTITY.test(x));
  return real.length && real.every((x) => b.some((y) => alike(x, y))) ? 1 : 0;
}
/** The one that is called so, or all that it may be. */
export function chosenOf<T>(word: string, list: readonly T[], name: (x: T) => string): T[] {
  const exact = list.filter((x) => name(x).toLowerCase() === word.toLowerCase());
  if (exact.length) return exact;
  const whole = list.filter((x) => meant(word, name(x)) === 2);
  return whole.length ? whole : list.filter((x) => meant(word, name(x)) === 1);
}
