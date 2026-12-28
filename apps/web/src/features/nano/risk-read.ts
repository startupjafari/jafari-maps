import type { Kind } from '../command/model';
import { nameIn } from './questions';
import { any } from './sky-read';

/* Requests about dangers: what has happened, who is in it, where to go, what to write down. Words only. */

export type RiskAsk =
  | { is: 'news'; where: string | null; days: number; km: number | null }
  | { is: 'who'; where: string | null; kind: Kind | null; km: number | null }
  | { is: 'smoke'; where: string | null }
  | { is: 'flood'; where: string | null; rise: number }
  | { is: 'help'; where: string | null }
  | { is: 'leave'; where: string | null; to: string | null; kind: Kind | null; km: number | null }
  | { is: 'channels' }
  | { is: 'journal' }
  | { is: 'note'; text: string }
  | { is: 'drill'; where: string | null; kind: Kind; magnitude: number | null; km: number | null }
  | { is: 'drill-end' }
  | { is: 'weather-all'; day: number };

const KINDS: readonly [Kind, RegExp][] = [
  ['earthquake', any('землетрясен\\p{L}*|толч\\p{L}*|жер сілкін\\p{L}*|зілзала\\p{L}*|(?:earth)?quakes?')],
  ['fire', any('пожар\\p{L}*|гор(?:ит|ел[аои]?|ение|ения)|огн\\p{L}*|огонь|өрт\\p{L}*|(?:wild)?fires?|blaze')],
  ['flood', any('наводнен\\p{L}*|паводк\\p{L}*|паводок|потоп\\p{L}*|су тасқын\\p{L}*|тасқын\\p{L}*|floods?|flooding')],
  ['storm', any('ураган\\p{L}*|тайфун\\p{L}*|шторм\\p{L}*|бур[яеиюь]\\p{L}*|дауыл\\p{L}*|storms?|hurricanes?|typhoons?')],
  ['volcano', any('вулкан\\p{L}*|извержен\\p{L}*|жанартау\\p{L}*|volcano\\p{L}*|eruptions?')],
];
export const kindIn = (s: string): Kind | null => KINDS.find(([, r]) => r.test(s))?.[0] ?? null;

const DROP = new RegExp(
  [
    'что$|чего$|нового|случил|произош|происход|стряс|новост|рядом|поблиз|вокруг|около|возле|недалеко|вблизи|сутки|суток|день|ночь|сегодня|неделю|час|жаным|маңым|төңірек|болды|болып|жатыр|тәулік|апта|соңғы|happen|near|nearby|around|last|hours?$|day$|week|news|today|past',
    'кто|кого|сколько|людей|жител|школ|больниц|попада|попал|зон|радиус|затрон|пострада|окажет|находит|кім|тұрғын|мектеп|аурухана|аймақ|аймағ|қамти|who|people|residents|schools?$|hospital|zone|within|affected|radius|inside|эпицентр|epicent',
    'землетряс|толч|пожар|горит|горел|огн|огонь|жер$|сілкін|зілзала|өрт|quake|earthquake|fire|wildfire|blaze|наводнен|павод|потоп|тасқын|flood|ураган|тайфун|шторм|бур[яеи]|дауыл|storm|hurricane|typhoon|вулкан|извержен|жанартау|volcan|erupt',
    'куда|снесет|понесет|пойдет|уйдет|унесет|дует|дойдет|дым|гарь|түтін|қайда|барады|ұшады|smoke|where|go$|goes|drift|blow|will|move|heading',
    'затопит|затоплен|зальет|залит|подтоп|подъем|поднимет|подняти|уровн|вод[аыуе]|река|реки|су$|суы|көтеріл|басады|деңгей|water|rise|rises|level|river|metre|meter|метр|м$|m$|при$|егер|if$',
    'ближайш|больниц|пожарн|част[ьи]|укрыт|убежищ|спаст|бежать|прятат|скор|травмпункт|бомбоубеж|экстренн|служб|станц|жақын|панаж|баспана|паналай|nearest|closest|shelter|emergency|services|hide|safe|безопасн|қауіпсіз',
    'план|эваку|выезд|выехать|уехать|вывезти|объезд|обход|избег|көшіру|шығу|айналып|evacuat|plan|leave|escape|avoid|route|out$|маршрут|опасн|қауіп|danger',
    'учен|учеб|тревог|начн|начат|запуст|провед|создай|объяв|условн|оқу|жаттығу|дабыл|баста|өткіз|drill|exercise|training|start|run$|магнитуд|балл|magnitude|силой|км$|km$|километр',
    'есть|было|был|была|ли$|мне|мен|меня|нас|нами|все|всё|какие|какой|ма$|ме$|ба$|бе$|the|of$|is$|are$|has$|have$|was$|were$|a$|an$|with|от$|до$|және|ең',
  ].map((p) => `^(?:${p})`).join('|'),
);
const KM = /(\d+(?:[.,]\d+)?)\s*(?:км|км\.|километр\p{L}*|km|kilomet\p{L}*|шақырым\p{L}*)(?!\p{L})/iu;
const METRES = /(\d+(?:[.,]\d+)?)\s*(?:-?\s*)(?:м(?!\p{L})|метр\p{L}*|m(?!\p{L})|met(?:re|er)s?)/iu;
const number = (m: RegExpExecArray | null) => (m ? Number(m[1]!.replace(',', '.')) : null);

const HAPPENED = any('случил\\p{L}*|произош\\p{L}*|происход\\p{L}*|стряс\\p{L}*|что нового|не болды|не болып|болған оқиға\\p{L}*|happen\\p{L}*|what(?:[’\']s| is) new');
const BESIDE = any('рядом|поблизости|вокруг|около|возле|недалеко|вблизи|жанымда|маңымда|маңында|төңірегі\\p{L}*|near|nearby|around');
const LATELY = any('за (?:последни\\p{L}* )?(?:сутки|день|ночь|24 часа|неделю)|сегодня|за последнее время|соңғы (?:тәулік\\p{L}*|24 сағат\\p{L}*|апта\\p{L}*)|бір тәулікте|today|(?:last|past) (?:24 hours|day|night|week)|overnight');
const WHO = any('кто|кого|сколько (?:людей|жителей|школ\\p{L}*|больниц\\p{L}*)|люди|жители|школы|больницы|кім\\p{L}*|қанша адам|тұрғындар|мектептер|who|how many (?:people|schools|hospitals)|people|schools|hospitals');
const ZONE = any('в\\s+(?:опасн\\p{L}*\\s+)?зон\\p{L}*|попад\\p{L}*|попал\\p{L}*|под удар\\p{L}*|пострада\\p{L}*|затрон\\p{L}*|рядом с (?:пожар|землетряс|эпицентр|огн)\\p{L}*|(?:около|возле|вокруг) (?:пожар|эпицентр|огн|вулкан)\\p{L}*|аймағында|қамтылған|зардап\\p{L}*|in the (?:danger )?(?:zone|area)|affected|within|near the (?:fire|quake|earthquake|epicent\\p{L}*)');
const SMOKE = any('дым\\p{L}*|гар(?:ь|и|ью)|түтін\\p{L}*|smoke|plume');
const GOES = any('куда|снес[её]т|понес[её]т|пойд[её]т|унес[её]т|дойд[её]т|қайда|барады|жетеді|where|go|drift\\p{L}*|blow\\p{L}*|reach|heading');
const COVERS = any('затоп\\p{L}*|зал(?:ь[её]т|ит\\p{L}*)|подтоп\\p{L}*|под водой|су бас\\p{L}*|су астында|flood\\p{L}*|under ?water|submerge\\p{L}*');
const RISES = any('подъ[её]м\\p{L}*|подн[ия]\\p{L}*|на|көтеріл\\p{L}*|rises?|rose|by|уровн\\p{L}*');
const SHELTER = any('укрыти\\p{L}*|убежищ\\p{L}*|бомбоубежищ\\p{L}*|укрыться|спрятаться|куда бежать|паналайтын|баспана\\p{L}*|панажай\\p{L}*|shelters?|take cover');
const SERVICES = [any('больниц\\p{L}*|госпитал\\p{L}*|аурухана\\p{L}*|hospitals?'), any('пожарн\\p{L}*|өрт сөндіру\\p{L}*|fire stations?'), any('полици\\p{L}*|полиция\\p{L}*|police'), SHELTER];
const EMERGENCY = any('экстренн\\p{L}* служб\\p{L}*|спасател\\p{L}*|шұғыл қызмет\\p{L}*|emergency services');
const CLOSE = any('ближайш\\p{L}*|рядом|где|поблизости|жақын\\p{L}*|қайда|маңындағы|nearest|closest|near|nearby|where');
const LEAVE = any('эваку\\p{L}*|көшіру\\p{L}*|evacuat\\p{L}*|escape route|(?:выехать|уехать|выезд\\p{L}*|вывезти|объезд\\p{L}*|объехать|шығу|айналып|drive|get out|leave|route).{0,60}(?:пожар\\p{L}*|опасн\\p{L}*|зон\\p{L}*|огн\\p{L}*|наводнен\\p{L}*|землетряс\\p{L}*|өрт\\p{L}*|қауіп\\p{L}*|fire|danger\\p{L}*|flood\\p{L}*|quake)');
const OUTSIDE = any('telegram|телеграм\\p{L}*|тг|webhook|вебхук\\p{L}*|на почту|по почте|письм\\p{L}*|email|e-mail|поштаға|хат\\p{L}*|by mail');
const WARN = any('предупре\\p{L}*|уведом\\p{L}*|оповещ\\p{L}*|тревог\\p{L}*|сообщ\\p{L}*|присыла\\p{L}*|ескерт\\p{L}*|хабарла\\p{L}*|дабыл\\p{L}*|alerts?|warnings?|notif\\p{L}*|warn');
const JOURNAL = any('(?:дежурн\\p{L}* )?журнал\\p{L}*(?: дежурн\\p{L}*| дежурств\\p{L}*)?|кезекші\\p{L}* журнал\\p{L}*|duty (?:log|journal)|кто (?:принял|взял) (?:тревог\\p{L}*|предупрежден\\p{L}*|оповещен\\p{L}*)|дабылды кім қабылда\\p{L}*|who (?:took|acknowledged) the (?:alert|alarm)');
const ON_DUTY = any('дежурн\\p{L}*|дежурств\\p{L}*|кезекші\\p{L}*|duty|принял|взял|қабылда\\p{L}*|took|acknowledged');
const NOTE = /^\s*(?:запиши|запишите|внеси|добавь|занеси)\s+в\s+(?:дежурный\s+)?журнал(?:\s+дежурств\p{L}*)?\s*[:,—-]?\s*(.+)$|^\s*(?:кезекші\s+)?журналға\s+жаз(?:ып\s+қой)?\s*[:,—-]?\s*(.+)$|^\s*(?:write|note|log|put)\s+(?:down\s+)?(?:in(?:to)?|to)\s+the\s+(?:duty\s+)?(?:journal|log)\s*[:,—-]?\s*(.+)$/iu;
const DRILL = any('уч[её]бн\\p{L}* тревог\\p{L}*|учени(?:е|я|й|ем|ями)|тренировочн\\p{L}* тревог\\p{L}*|оқу(?:-жаттығу)? дабыл\\p{L}*|оқу-жаттығу\\p{L}*|(?:emergency |training )?drills?|training (?:alarm|exercise)');
const BEGIN = any('начн\\p{L}*|начать|начинай|запуст\\p{L}*|провед\\p{L}*|создай|объяв\\p{L}*|устро\\p{L}*|баста\\p{L}*|өткіз\\p{L}*|жарияла\\p{L}*|start|begin|run|launch|hold');
const FINISH = any('законч\\p{L}*|заверш\\p{L}*|останов\\p{L}*|прекрат\\p{L}*|отбой|аяқта\\p{L}*|тоқтат\\p{L}*|end|stop|finish');
const WEATHER = any('погод\\p{L}*|прогноз\\p{L}*|ауа райы\\p{L}*|weather|forecast');
const PLACES = any('филиал\\p{L}*|точк(?:ам|ах|и)|магазин(?:ам|ах|ы|ов)|склад(?:ам|ах|ы|ов)|объект(?:ам|ах|ы|ов)|офис(?:ам|ах|ы|ов)|адрес(?:ам|ах|а|ов)|бөлімше\\p{L}*|нүктелер\\p{L}*|дүкендер\\p{L}*|қоймалар\\p{L}*|нысандар\\p{L}*|branches|stores|shops|warehouses|offices|sites|locations|addresses|my places|мо(?:им|их) мест\\p{L}*');
const ALL = any('вс[её]|всем|всех|каждо\\p{L}*|по|моим|моих|наш\\p{L}*|барлық|бүкіл|біздің|all|every|each|my|our|at');
/** A condition is for the reader of tables, a year for that of history. */
const PLAIN_WEATHER = /\d|(?<!\p{L})(?:где|какие|қай|which|where|дожд|снег|мороз|ветер)/iu;
const YEAR = /(?<!\d)(?:1[5-9]|20)\d\d(?!\d)/;

const ENDS = /(?:из|от|from)\s+(.+?)\s+(?:в(?!\s+объезд)|во|до|на|to)\s+(.+)$/iu;

export function readRiskText(text: string): RiskAsk | null {
  const s = text.replace(/[«»"“”?!]/g, ' ').replace(/\s+/g, ' ').trim();
  const where = (t = s) => nameIn(t.replace(KM, ' ').replace(METRES, ' ').replace(/\d+(?:[.,]\d+)?/g, ' '), DROP);
  const km = number(KM.exec(s));

  const note = NOTE.exec(text);
  if (note) return { is: 'note', text: (note[1] ?? note[2] ?? note[3])!.trim() };
  if (DRILL.test(s)) {
    if (FINISH.test(s) && !BEGIN.test(s)) return { is: 'drill-end' };
    if (!BEGIN.test(s) && !/^(?:уч[её]бн|учени|оқу|drill|training)/iu.test(s)) return null;
    const m = /(?:магнитуд\p{L}*|magnitude|силой|(?<!\p{L})m|балл\p{L}*)\s*(\d(?:[.,]\d)?)|(\d(?:[.,]\d)?)\s*(?:балл\p{L}*|магнитуд\p{L}*|magnitude)/iu.exec(s);
    return { is: 'drill', where: where(), kind: kindIn(s) ?? 'earthquake', magnitude: m ? Number((m[1] ?? m[2])!.replace(',', '.')) : null, km };
  }
  if (JOURNAL.test(s) && ON_DUTY.test(s)) return { is: 'journal' };
  if (OUTSIDE.test(s) && WARN.test(s)) return { is: 'channels' };
  if (WEATHER.test(s) && PLACES.test(s) && ALL.test(s) && !PLAIN_WEATHER.test(s)) return { is: 'weather-all', day: /послезавтра|бүрсігүні|day after tomorrow/i.test(s) ? 2 : /завтра|ертең|tomorrow/i.test(s) ? 1 : 0 };

  const kind = kindIn(s);
  if (LEAVE.test(s)) {
    const two = ENDS.exec(s.replace(/(?:в\s+объезд|в\s+обход|объезжая|минуя|избегая|avoiding|around)\s.*$/iu, ''));
    const [a, b] = two ? [where(two[1]!), where(two[2]!)] : [null, null];
    return { is: 'leave', where: two ? a : where(s), to: b, kind, km };
  }
  if (SMOKE.test(s) && GOES.test(s)) return { is: 'smoke', where: where() };
  const rise = number(METRES.exec(s));
  if (COVERS.test(s) && rise !== null && rise > 0 && rise <= 200 && RISES.test(s)) return { is: 'flood', where: where(), rise };
  if (CLOSE.test(s) || SHELTER.test(s)) {
    const n = SERVICES.filter((r) => r.test(s)).length;
    if (SHELTER.test(s) || EMERGENCY.test(s) || n > 1) return { is: 'help', where: where() };
  }
  if (WHO.test(s) && ZONE.test(s) && (kind || /зон|zone|аймағ|опасн|danger/iu.test(s))) return { is: 'who', where: where(), kind, km };
  if (HAPPENED.test(s) && !kind && !YEAR.test(s) && (BESIDE.test(s) || LATELY.test(s))) return { is: 'news', where: where(), days: /недел|апта|week/iu.test(s) ? 7 : 1, km };
  return null;
}
