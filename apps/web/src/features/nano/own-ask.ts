import { fold } from './own-find';
import { measures, roleOf, type Table, timesOf } from './own-table';
import { topicOf } from './plan';

export type Than = 'lt' | 'le' | 'gt' | 'ge' | 'eq';
export interface Condition {
  column: number;
  than: Than;
  /** A number in the units of the column, another column, or the average of the column itself. */
  value: number | { column: number } | 'average';
}
export type Aggregate = 'sum' | 'avg' | 'min' | 'max' | 'median';
export type Operation =
  | { do: 'all' }
  | { do: 'filter' }
  | { do: 'count' }
  | { do: 'paint'; column: number }
  | { do: 'top'; column: number; n: number; low: boolean }
  | { do: 'aggregate'; column: number; how: Aggregate }
  /** `column` `null`: how many rows. */
  | { do: 'group'; by: number; column: number | null; how: Aggregate; n: number | null; low: boolean };
export interface Query {
  operation: Operation;
  conditions: Condition[];
  values: { column: number; values: string[] }[];
  near: { km: number; place: string } | null;
  /** Only among the rows that are on the map now. */
  among: boolean;
}
export type Read =
  | { query: Query }
  /** Several columns fit, or none was named (`word` is empty). */
  | { choice: { key: string; word: string; columns: number[] } }
  | { lacks: 'column' | 'value'; word: string }
  | null;

/* ---- words ---- */

const RU = /^(?:[аеиоуыюяьй]|ой|ей|ий|ый|ая|яя|ое|ее|ие|ые|ую|юю|ом|ем|ам|ям|ым|им|ах|ях|ых|их|ов|ев|ью|ия|ии|ию|ого|его|ому|ему|ами|ями|ыми|ими|иям|иях|ией)?$/;
const KK = /^(?:лар|лер|дар|дер|тар|тер)?(?:ы|і|сы|сі)?(?:н?[ыі]ң|[дт][ыі]ң|[нд]?[ыі]|т[ыі]|н?[ае]|[ғгқк][ае]|[дт][ае]|нд[ае]|[ндт][ае]н|[мбп]ен|ндағы|ндегі|дағы|дегі|тағы|тегі)?$/;
const EN = /^(?:s|es|y|ies|'s|ed)?$/;
/** One word in different cases: only the endings may differ. */
export function sameWord(a: string, b: string): boolean {
  if (a === b) return true;
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  if (p < 3) return false;
  const [x, y] = [a.slice(p), b.slice(p)];
  return [RU, KK, EN].some((r) => r.test(x) && r.test(y));
}
export const sameName = (a: string, b: string) => sameWord(a, b) || sameWord(fold(a), fold(b));

/** Words for one thing in the three languages, so that "sales" finds "Выручка" when there is nothing closer. */
const CONCEPTS: readonly RegExp[] = [
  /^(?:выручк|доход|оборот|продаж|табыс|түсім|сатылым|сату|revenue|income|turnover|sales?$)/,
  /^(?:прибыл|пайда|profit)/,
  /^(?:план(?!ет)|жоспар|plan(?!et|e)|target)/,
  /^(?:факт|нақты|actual)/,
  /^(?:сотрудник|персонал|штат|работник|қызметкер|staff|employee|headcount)/,
  /^(?:расход|затрат|издерж|шығын|cost|expens)/,
  /^(?:цен[аыуе]$|стоимост|баға|price)/,
  /^(?:рейтинг|оценк|rating)/,
  /^(?:клиент|покупател|тұтынушы|customer|client)/,
  /^(?:площад|көлем|area$)/,
  /^(?:город|қала|city|cities|town)/,
  /^(?:област|регион|облыс|region|oblast)/,
];
const PLAN = CONCEPTS[2]!;
const FACT = [CONCEPTS[3]!, CONCEPTS[0]!];

const set = (s: string) => new Set(s.split(/\s+/));
export const STOP = set(
  `в во на по из от до к с со у о об за и или а но же ли бы не то что чем это эти этот мне нам нас мы я их его её ее где кто какой какая какие какое каких какую каком каким который которая которые которых у кого
  покажи показать покажите показывай найди найти выведи вывести отобрази отметь оставь дай дайте скажи посчитай подсчитай рассчитай есть был были будет можно нужно пожалуйста теперь сейчас только лишь там здесь карте карту карта
  таблице таблицы таблица файл файле файла столбец столбцу столбца колонка колонке список списком значение значения значением значению каждом каждому каждый каждая находятся находится расположены расположено мои моих моя мой наши наших наш числом размер размеру
  көрсет көрсетші көрсетіңіз тап табыңыз есепте есептеп бер маған біз қай қайда кім қандай бар және немесе мен бойынша үшін картада картадан карта кесте кестеде кестеден файлда тек ғана осы бұл сол орналасқан болатын болған баған бағаны мәні мәнінен қазір
  нан нен дан ден тан тен да де та те
  the a an of in on at to by for with from is are was were be there which what where who whose that than and or me my our us show find list give tell display put mark please now only just map table file column value values each per every have has having do does it its them these those located did
  из них среди олардың ішінен among them`,
);
/** What rows are called when the table does not say it itself. */
export const ENTITY = /^(?:филиал|точ(?:к|ек)|строк|строч|объект|магазин|офис|склад|отделени|компани|запис|нысан|нүкте|дүкен|кеңсе|қойма|жолдар|бөлімше|branch|store|shop|offic|points?$|row|site|warehouse|records?$|item|location)/;
const ALL = /^(?:все|всё|всех|всю|весь|всем|барлы(?:ғы|қ)\p{L}*|бәрі\p{L}*|all|everything|reset|сбрось|сбросить|верни|обратно|заново)$/u;
const LESS = /^(?:меньш\p{L}*|ниже|мен(?:ее|ьше)|дешевле|хуже|төмен|аз|кем|кемірек|төменірек|below|under|less|lower|fewer|<)$/u;
const MORE = /^(?:больш(?:е|ий|ая|ие)|выше|более|свыше|дороже|лучше|превы\p{L}*|көп|жоғары|артық|астам|асатын|above|over|more|greater|higher|exceed\p{L}*|>)$/u;
const LESS_OR = /^(?:≤)$/;
const MORE_OR = /^(?:≥)$/;
const DONE = /^(?:выполн\p{L}*|перевыполн\p{L}*|достиг\p{L}*|орында\p{L}*|met|reached?|achieved?)$/u;
const UNDONE = /^(?:невыполн\p{L}*|недовыполн\p{L}*|орындама\p{L}*|missed)$/u;
const TOP = /^(?:топ|top|лучш\p{L}*|best|үздік\p{L}*|лидер\p{L}*|крупнейш\p{L}*|largest|highest|biggest)$/u;
const BOTTOM = /^(?:худш\p{L}*|worst|bottom|антитоп|аутсайдер\p{L}*|lowest|smallest|наименьш\p{L}*)$/u;
const MOST = /^(?:сам(?:ый|ая|ое|ые|ых|ую|ой|ого|ому|ым|ыми)|ең|most|least)$/;
const LITTLE = /^(?:низк|маленьк|мал|дешев|плох|убыточ|төмен|аз|нашар|кіші|least|low|small|cheap)/;
const GREAT = /^(?:высок|больш|крупн|дорог|хорош|прибыльн|успешн|доходн|жоғары|көп|үлкен|жақсы|most|high|big|large|great)/;
const HOW: readonly [Aggregate, RegExp][] = [
  ['sum', /^(?:сумм\p{L}*|итого|итог|всего|общ(?:ая|ий|ее|ую|ей|его)|суммарн\p{L}*|қосынды\p{L}*|жиынты\p{L}*|жалпы|sum|total|overall)$/u],
  ['avg', /^(?:средн\p{L}*|в\s?среднем|орташа\p{L}*|average|mean|avg)$/u],
  ['median', /^(?:медиан\p{L}*|median)$/u],
  ['min', /^(?:минимальн\p{L}*|минимум\p{L}*|мин|ең\s?азы|наименьш\p{L}*|minimum|minimal|min)$/u],
  ['max', /^(?:максимальн\p{L}*|максимум\p{L}*|макс|наибольш\p{L}*|maximum|maximal|max)$/u],
];
const COUNT = /^(?:сколько|количеств\p{L}*|число|қанша|неше|саны|count|many|number|much|how)$/u;
const GROUP = /^(?:сгруппир\p{L}*|группир\p{L}*|группа\p{L}*|разбей|разбить|разбивк\p{L}*|разрез\p{L}*|раздели\p{L}*|топта\p{L}*|топтастыр\p{L}*|group|grouped|breakdown|split)$/u;
const BY = /^(?:по|by|per|бойынша)$/;
const NEAR = /^(?:радиус\p{L}*|radius|within|вокруг|around|рядом|маңында\p{L}*|айнала\p{L}*|дальше|далее|ближе|farther|further|жақын)$/u;
const KM = /^(?:км|km|kms|километр\p{L}*|kilomet\p{L}*|шақырым\p{L}*)$/u;
const FROM = /^(?:от|of|from|вокруг|around|to|до|к|около|near)$/;
const ABLATIVE = /(?:[ндт][ае]н)$/;
const NOT = /^(?:не|not|no)$/;
const OTHER_THINGS = /отч[её]т|pdf|report|маршрут|route|directions|доехать|проехать|экскурси|есеп(?!те)/;

interface Token {
  /** In small letters. */
  w: string;
  /** As written. */
  raw: string;
  num?: { value: number; times: boolean; percent: boolean };
  used?: boolean;
}
const NUMBER = /(?<![\p{L}\d])-?\d{1,3}(?:[ \u00A0\u202F]\d{3})+(?:[.,]\d+)?(?!\d)|-?\d{1,3}(?:,\d{3}){2,}|-?\d+(?:[.,]\d+)?/u;
const WORDS = new RegExp(`${NUMBER.source}|\\p{L}+(?:[-’']\\p{L}+)*|[%<>=≤≥]`, 'gu');
export function tokens(text: string): Token[] {
  const out: Token[] = [];
  for (const [raw] of text.matchAll(WORDS)) {
    const w = raw.toLowerCase().replace(/ё/g, 'е');
    const before = out[out.length - 1];
    if (/\d/.test(raw)) {
      // The dash of "топ-5" is not a minus.
      const s = raw.replace(/[ \u00A0\u202F]/g, '').replace(/^-/, before && !/\s-\d/.test(text) ? '' : '-');
      out.push({ w, raw, num: { value: Number(/,\d{3},/.test(s) ? s.replace(/,/g, '') : s.replace(',', '.')), times: false, percent: false } });
      continue;
    }
    if (before?.num) {
      const t = timesOf(w);
      if (t) {
        before.num = { ...before.num, value: before.num.value * t, times: true };
        // "5 миллионнан": the ending belongs to what is compared.
        continue;
      }
      if (w === '%' || /^(?:процент\p{L}*|пайыз\p{L}*|percent)$/u.test(w)) {
        before.num.percent = true;
        continue;
      }
      if (/^(?:тенге|теңге\p{L}*|тг|kzt|руб\p{L}*|доллар\p{L}*|dollars?|tenge)$/u.test(w)) continue;
    }
    if (/^(?:нуля|ноль|нулю|нөлден|zero)$/.test(w)) out.push({ w, raw, num: { value: 0, times: true, percent: false } });
    else if (w !== '=' && w !== '%') out.push({ w, raw });
  }
  return out;
}

export const headWords = (t: Table) => t.columns.map((c) => tokens(c.label).filter((x) => !x.num && (x.w.length > 2 || c.label.length < 4) && !STOP.has(x.w)).map((x) => x.w).concat(c.label.match(/\d{4}/g) ?? []));

/** `picked`: what was chosen before for the same words. */
export function readQuery(text: string, table: Table, picked: ReadonlyMap<string, number>): Read {
  const all = tokens(text);
  if (!all.length || OTHER_THINGS.test(text.toLowerCase())) return null;
  const heads = headWords(table);
  const nums = measures(table);
  const nameColumn = roleOf(table, 'name');
  const score = (w: string, c: number) => {
    const hs = heads[c]!;
    if (hs.some((h) => sameName(w, h))) return 2;
    const concept = CONCEPTS.find((r) => r.test(w));
    return concept && hs.some((h) => concept.test(h)) ? 1 : 0;
  };
  const about = (w: string, columns: readonly number[]) => columns.some((c) => score(w, c));
  const everyColumn = table.columns.map((_, i) => i);
  const entity = (t: Token) => !t.num && (ENTITY.test(t.w) || (nameColumn >= 0 && heads[nameColumn]!.some((h) => sameName(t.w, h))));

  type Resolved = { column: number } | { choice: { key: string; word: string; columns: number[] } } | null;
  /** The column that a part of the request names. */
  const resolve = (part: readonly Token[], columns: readonly number[]): Resolved => {
    const list = part.filter((t) => (!t.num || /^\d{4}$/.test(t.w)) && !t.used);
    const named = columns
      .map((c) => {
        const own = list.map((t) => (t.num ? (heads[c]!.includes(t.w) ? 2 : 0) : STOP.has(t.w) ? 0 : score(t.w, c)));
        const covered = heads[c]!.filter((h) => list.some((t) => sameName(t.w, h) || CONCEPTS.some((r) => r.test(t.w) && r.test(h)))).length;
        return { c, points: own.reduce<number>((a, b) => a + b, 0), whole: covered === heads[c]!.length };
      })
      .filter((x) => x.points);
    if (!named.length) return null;
    const most = Math.max(...named.map((x) => x.points));
    const best = named.filter((x) => x.points === most);
    const whole = best.filter((x) => x.whole);
    const last = whole.length ? whole : best;
    if (last.length === 1) return { column: last[0]!.c };
    const word = list.filter((t) => !STOP.has(t.w) && last.some((x) => score(t.w, x.c))).map((t) => t.raw).join(' ');
    const key = fold(word);
    const chosen = picked.get(key);
    return chosen !== undefined && columns.includes(chosen) ? { column: chosen } : { choice: { key, word, columns: last.map((x) => x.c) } };
  };
  const askFor = (key: string, columns: readonly number[]): Resolved => {
    const chosen = picked.get(key);
    if (chosen !== undefined && columns.includes(chosen)) return { column: chosen };
    return columns.length === 1 ? { column: columns[0]! } : columns.length ? { choice: { key, word: '', columns: [...columns] } } : null;
  };

  const hasColumn = all.some((t) => !t.num && !STOP.has(t.w) && about(t.w, everyColumn.filter((c) => c !== nameColumn)));
  const hasEntity = all.some(entity);
  if (!hasColumn && topicOf(text)) return null;
  const among = /(?<!\p{L})(?:из них|среди них|из этих|олардың ішінде|олардың ішінен|among them|of them|of these)(?!\p{L})/iu.test(text);

  /* What is near a place. */
  let near: Query['near'] = null;
  const km = all.findIndex((t, i) => t.num && KM.test(all[i + 1]?.w ?? ''));
  if (km >= 0 && (hasEntity || all.some((t) => NEAR.test(t.w)))) {
    const free = (t: Token | undefined): t is Token => !!t && !t.num && !STOP.has(t.w) && !entity(t) && !NEAR.test(t.w) && !BY.test(t.w) && !about(t.w, nums) && !LESS.test(t.w) && !MORE.test(t.w) && !COUNT.test(t.w) && !ALL.test(t.w);
    let words: Token[] = [];
    for (let i = km + 2; i < all.length && !words.length; i++) {
      if (!FROM.test(all[i]!.w) && !NEAR.test(all[i]!.w)) continue;
      for (let k = i + 1; free(all[k]); k++) words.push(all[k]!);
    }
    let place = words.map((t) => t.raw).join(' ');
    if (!words.length) {
      // "Астанадан 100 км радиуста"
      for (let k = km - 1; free(all[k]) && words.length < 3; k--) words.unshift(all[k]!);
      if (!words.length) for (let k = km + 2; k < all.length && !words.length; k++) if (free(all[k]) && ABLATIVE.test(all[k]!.w)) words = [all[k]!];
      place = words.map((t) => t.raw).join(' ').replace(ABLATIVE, '');
    }
    if (words.length) {
      near = { km: all[km]!.num!.value, place };
      for (const t of [all[km]!, all[km + 1]!, ...words]) t.used = true;
    }
  }

  // How far it is from one place to another is not in the table.
  if (!near && all.some((t) => KM.test(t.w)) && !hasColumn) return null;

  /* Names of towns and other words that stand in the cells. */
  const values: Query['values'] = [];
  const sure = (r: Resolved) => (r && 'column' in r ? r.column : null);
  table.columns.forEach((c, i) => {
    if (c.kind !== 'text' || c.role === 'address' || c.role === 'pair' || i === nameColumn) return;
    const different = [...new Set(table.cells.map((r) => r[i]).filter((v) => typeof v === 'string'))] as string[];
    if (different.length > 500) return;
    const hits = different.flatMap((v) => {
      const ws = tokens(v).filter((t) => t.w.length > 1).map((t) => t.w);
      const mine = all.filter((t) => !t.used && !STOP.has(t.w) && ws.some((w) => (t.num ? t.w === w : sameName(t.w, w))));
      return ws.length && ws.every((w) => mine.some((t) => (t.num ? t.w === w : sameName(t.w, w)))) ? [{ v, mine }] : [];
    });
    if (!hits.length) return;
    // "Алматинская область" is not also "Алматы".
    const most = Math.max(...hits.map((h) => h.mine.length));
    const best = most > 1 ? hits.filter((h) => h.mine.length === most || h.mine.every((t) => !hits.some((x) => x.mine.length === most && x.mine.includes(t)))) : hits;
    values.push({ column: i, values: best.map((h) => h.v) });
    best.forEach((h) => h.mine.forEach((t) => (t.used = true)));
  });

  /* The operation: its words first, then its column. */
  const rest = () => all.filter((t) => !t.used);
  const word = (r: RegExp) => rest().find((t) => !t.num && r.test(t.w));
  const take = (...ts: (Token | undefined)[]) => ts.forEach((t) => t && (t.used = true));
  const conditions: Condition[] = [];
  let choice: Read = null;
  let lacking: Read = null;
  const settle = (r: Resolved, orLack = true): number | null => {
    if (r && 'choice' in r) choice ??= { choice: r.choice };
    else if (!r && orLack) lacking ??= { lacks: 'column', word: '' };
    return sure(r);
  };

  const group = word(GROUP);
  take(group);
  const count = word(COUNT);
  let [top, low]: [boolean, boolean] = [false, false];
  let one = false;
  const best = word(TOP);
  const worst = word(BOTTOM);
  const most = word(MOST);
  if (best || worst) {
    [top, low] = [true, !!worst && !best];
    take(best, worst, most);
  } else if (most) {
    const k = all.indexOf(most);
    // "5 самых прибыльных", "самая большая прибыль"
    const next = all[k + 1];
    if (next && !next.num && (LITTLE.test(next.w) || GREAT.test(next.w) || about(next.w, nums) || /least|most/.test(most.w))) {
      [top, low] = [true, LITTLE.test(next.w) || most.w === 'least'];
      one = /^(?:самая|самый|самое|самую|самой|ең|most|least)$/.test(most.w) && !rest().some((t) => t.num);
      take(most);
      if (!about(next.w, nums)) take(next);
    }
  }
  let n = 5;
  if (top) {
    const number = rest().find((t) => t.num && !t.num.times && !t.num.percent && Number.isInteger(t.num.value) && t.num.value > 0 && !/^(?:19|20)\d\d$/.test(t.w));
    const k = number ? all.indexOf(number) : -1;
    // "топ-5 ... больше 10": the number of a comparison is not how many.
    if (number && !(k > 0 && (LESS.test(all[k - 1]!.w) || MORE.test(all[k - 1]!.w)))) {
      n = Math.min(100, number.num!.value);
      take(number);
    }
  }
  let how: Aggregate | null = null;
  for (const [a, r] of HOW) {
    const t = word(r);
    const k = t ? all.indexOf(t) : -1;
    // "выше среднего" compares, it does not ask for the average.
    if (!t || how || (a === 'avg' && k > 0 && all.slice(Math.max(0, k - 2), k).some((x) => LESS.test(x.w) || MORE.test(x.w)))) continue;
    if (a === 'sum' && count && /^всего$/.test(t.w)) continue;
    how = a;
    take(t);
  }

  /* Comparisons. */
  type Mark = { at: number; to: number; than: Than; plan?: boolean };
  const marks: Mark[] = [];
  const not = (i: number) => NOT.test(all[i - 1]?.w ?? '');
  all.forEach((t, i) => {
    if (t.used || t.num) return;
    const direct = all[i + 1]?.num && !all[i + 1]!.used && !KM.test(all[i + 2]?.w ?? '');
    const than: Than | null =
      LESS_OR.test(t.w) ? 'le' : MORE_OR.test(t.w) ? 'ge' : LESS.test(t.w) ? (not(i) ? 'ge' : 'lt') : MORE.test(t.w) ? (not(i) ? 'le' : 'gt') : (t.w === 'от' || t.w === 'from') && direct ? 'ge' : t.w === 'до' && direct ? 'le' : null;
    if (than) marks.push({ at: i, to: i, than });
    else if ((UNDONE.test(t.w) || (DONE.test(t.w) && not(i))) && about('план', nums)) marks.push({ at: i, to: i, than: 'lt', plan: true });
    else if (DONE.test(t.w) && about('план', nums)) marks.push({ at: i, to: i, than: 'ge', plan: true });
  });
  // "больше ... чем": one comparison in two words is counted once.
  let previous: number | null = null;
  marks.forEach((m, k) => {
    const kazakh = /^(?:төмен|аз|кем|кемірек|төменірек|көп|жоғары|артық|астам|асатын)$/.test(all[m.at]!.w);
    // A clause goes from the middle between two comparisons, at "и" if there is one.
    const cut = (a: number, b: number) => {
      const i = all.findIndex((t, x) => x > a && x < b && /^(?:и|а|но|and|but|және|бірақ)$/.test(t.w));
      return i >= 0 ? i : b;
    };
    const from = k ? cut(marks[k - 1]!.at, m.at) + (cut(marks[k - 1]!.at, m.at) === m.at ? 0 : 1) : 0;
    const to = k < marks.length - 1 ? cut(m.at, marks[k + 1]!.at) : all.length;
    const clause = all.slice(from, to);
    const at = m.at - from;
    const free = (t: Token) => !t.used;
    const number = kazakh ? [...clause.slice(0, at)].reverse().find((t) => t.num && free(t)) : (clause.slice(at + 1).find((t) => t.num && free(t)) ?? clause.slice(0, at).find((t) => t.num && free(t)));
    all[m.at]!.used = true;
    if (m.plan) {
      const plans = nums.filter((c) => heads[c]!.some((h) => PLAN.test(h)));
      const right = settle(plans.length === 1 ? { column: plans[0]! } : resolve([{ w: 'план', raw: 'план' }], plans));
      if (right === null) return;
      const left = settle(leftOf(clause.filter((t) => !PLAN.test(t.w)), right));
      if (left !== null) conditions.push({ column: left, than: m.than, value: { column: right } });
      return;
    }
    if (number) {
      number.used = true;
      let r = resolve(clause, nums);
      if (!r && previous !== null) r = { column: previous };
      if (!r && !hasEntity) return;
      const column = settle(r ?? (rest().some(unknown) ? null : askFor('than', nums)));
      if (column === null) return;
      previous = column;
      const { value, times } = number.num!;
      const c = table.columns[column]!;
      // "от 5 до 10 млн": the word belongs to both.
      const next = marks[k + 1] && all.slice(marks[k + 1]!.at).find((t) => t.num);
      const shared = !times && next?.num?.times && resolve(all.slice(marks[k + 1]!.at), nums) === null ? timesIn(text) : 1;
      conditions.push({ column, than: m.than, value: times || shared > 1 ? (value * shared) / c.scale : value });
      return;
    }
    let [left, right] = [clause.slice(0, at), clause.slice(at + 1)];
    if (kazakh) {
      const last = left.findLastIndex((t) => ABLATIVE.test(t.w));
      // "План мәнінен": the ending stands on the word for "value".
      const k = last > 0 && /^мән/.test(left[last]!.w) ? last - 1 : last;
      if (k < 0 || !about(left[k]!.w, nums)) return;
      // "сату жоспарынан": what stands right before and names the same column belongs to it.
      right = [left[k]!];
      left = left.slice(0, k);
    }
    const average = right.find((t) => HOW[1]![1].test(t.w));
    const second = resolve(right, nums);
    if (average && !second) {
      average.used = true;
      const column = settle(resolve(left, nums) ?? (hasEntity ? askFor('than', nums) : null), hasEntity);
      if (column !== null) conditions.push({ column, than: m.than, value: 'average' });
      return;
    }
    if (!second) return;
    const r = settle(second);
    if (r === null) return;
    const l = settle(leftOf(left, r));
    if (l !== null) conditions.push({ column: l, than: m.than, value: { column: r } });
  });
  /** What is compared with the plan when it was not named: the fact, the revenue, or the user is asked. */
  function leftOf(part: readonly Token[], right: number): Resolved {
    const others = nums.filter((c) => c !== right);
    const named = resolve(part, others);
    if (named) return named;
    for (const r of FACT) {
      const like = others.filter((c) => heads[c]!.some((h) => r.test(h)) && !heads[c]!.some((h) => PLAN.test(h)));
      if (like.length === 1) return { column: like[0]! };
    }
    return askFor('left', others.filter((c) => !table.columns[c]!.plain));
  }
  function unknown(t: Token): boolean {
    return !t.used && !t.num && !STOP.has(t.w) && !entity(t) && !about(t.w, everyColumn) && ![ALL, COUNT, NEAR, KM, BY, FROM, NOT, LESS, MORE, DONE, MOST, GREAT, LITTLE].some((r) => r.test(t.w)) && !HOW.some(([, r]) => r.test(t.w));
  }

  const strange = rest().filter(unknown);
  const texts = everyColumn.filter((c) => table.columns[c]!.kind === 'text' && c !== nameColumn && table.columns[c]!.role !== 'address' && table.columns[c]!.role !== 'pair');
  // The words of a comparison are done with; what is left names the column of the operation.
  const compared = new Set(conditions.flatMap((c) => [c.column, ...(typeof c.value === 'object' ? [c.value.column] : [])]));
  const by = all.findIndex((t) => BY.test(t.w));
  const afterBy = by < 0 ? [] : all[by]!.w === 'бойынша' ? all.slice(0, by) : all.slice(by + 1);
  const metric = (): Resolved => {
    const after = resolve(afterBy, nums);
    if (after) return after;
    const r = resolve(rest(), nums);
    // "топ-5 с выручкой ниже плана": the column of the comparison was not named for the top.
    return r && 'column' in r && compared.has(r.column) && !how ? null : r;
  };
  const category = (part: readonly Token[]): Resolved => {
    const r = resolve(part.filter((t) => !entity(t)), texts);
    return r && 'column' in r && values.some((v) => v.column === r.column) ? null : r;
  };
  const done = (operation: Operation): Read => choice ?? { query: { operation, conditions, values, near, among } };
  const tableish = hasEntity || hasColumn;
  const wrong = (): Read => {
    if (choice) return choice;
    if (!strange.length) return null;
    if (!tableish) return null;
    const k = all.indexOf(strange[0]!);
    const afterWordBy = by >= 0 && k > by && all[by]!.w !== 'бойынша' && !resolve(afterBy, everyColumn);
    return { lacks: afterWordBy ? 'column' : 'value', word: strange.map((t) => t.raw).join(' ') };
  };

  const operation = !!(group || top || how || count);
  if (operation || conditions.length || near) {
    // A thing that the table knows nothing of: said, or left to the map when the request is not of the table at all.
    if (strange.length) return wrong();
  }
  if (choice) return choice;
  if (lacking && (operation || hasEntity || hasColumn) && !conditions.length && marks.length) return hasEntity || hasColumn ? lacking : null;

  if (group || (by >= 0 && !top && category(afterBy) && !resolve(afterBy, nums) && (how || count || resolve(all.slice(0, by), nums)))) {
    const c = settle(category(afterBy) ?? category(rest()) ?? askFor('group', texts));
    if (c === null) return choice ?? (tableish ? { lacks: 'column', word: '' } : null);
    const m = resolve(rest(), nums);
    const column = m && 'column' in m && !(count && hasEntity) ? m.column : null;
    if (m && 'choice' in m) return { choice: m.choice };
    return done({ do: 'group', by: c, column, how: how ?? (column !== null && table.columns[column]!.kind === 'percent' ? 'avg' : 'sum'), n: null, low: false });
  }
  if (top) {
    const m = metric();
    if (!m && !tableish && rest().some((t) => !STOP.has(t.w))) return null;
    const column = settle(m ?? askFor('metric', nums.filter((c) => !table.columns[c]!.plain)));
    if (column === null) return choice ?? { lacks: 'column', word: '' };
    const c = one ? null : sure(category(by >= 0 && all[by]!.w !== 'бойынша' ? all.slice(0, by) : rest()));
    if (c !== null) return done({ do: 'group', by: c, column, how: table.columns[column]!.kind === 'percent' ? 'avg' : 'sum', n, low });
    return done(one ? { do: 'aggregate', column, how: low ? 'min' : 'max' } : { do: 'top', column, n, low });
  }
  if (how) {
    const m = metric();
    if (!m && !tableish && rest().some((t) => !STOP.has(t.w))) return null;
    const column = settle(m ?? askFor('metric', nums.filter((c) => !table.columns[c]!.plain)));
    if (column === null) return choice ?? { lacks: 'column', word: '' };
    return done({ do: 'aggregate', column, how });
  }
  if (count) {
    const m = metric();
    if (m && 'choice' in m) return { choice: m.choice };
    if (m && !hasEntity) return done({ do: 'aggregate', column: m.column, how: table.columns[m.column]!.kind === 'percent' ? 'avg' : 'sum' });
    return hasEntity || values.length || conditions.length || near ? done({ do: 'count' }) : null;
  }
  if (conditions.length || near) return done({ do: 'filter' });
  // "покажи Алматы" is a flight, "покажи филиалы в Алматы" and "только Алматы" are about the table.
  if (values.length) return !strange.length && (hasEntity || all.some((t) => /^(?:только|лишь|тек|only|just)$/.test(t.w))) ? done({ do: 'filter' }) : null;
  if (strange.length) return null;
  const left = rest().filter((t) => !STOP.has(t.w));
  if (left.some((t) => ALL.test(t.w)) && left.every((t) => ALL.test(t.w) || entity(t))) return done({ do: 'all' });
  if (left.length && left.every((t) => !t.num && !entity(t))) {
    const c = resolve(left, nums);
    if (c && 'choice' in c) return { choice: c.choice };
    if (c) return done({ do: 'paint', column: c.column });
  }
  return hasEntity && left.every(entity) ? done({ do: 'all' }) : null;
}

/** The word of the last number with one: "от 5 до 10 млн". */
function timesIn(text: string): number {
  const found = [...text.matchAll(/\d\s*(\p{L}+)/gu)].map((m) => timesOf(m[1]!.toLowerCase())).filter((t) => t !== null);
  return found[found.length - 1] ?? 1;
}
