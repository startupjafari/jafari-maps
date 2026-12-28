import type { Language, LngLat } from '@jafari/maps';
import { answersDict } from '../../i18n/nano-answers';
import { knowDict } from '../../i18n/nano-know';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { t } from '../../i18n';
import { api, isAbort } from '../../lib/api';
import type { Place } from './facts';
import type { Answer, Doing } from './turns';

/*
 * The encyclopedia of the server (crates/know): facts of Wikidata and sentences of Wikipedia. Nothing is written here that is not there; what the
 * model says by itself always carries its mark.
 */

interface KnownValue { name?: string; at?: LngLat; value?: number | string }
export interface Known {
  is: string;
  subject: { id: number; name: string; about: string | null; at: LngLat | null; kind: string };
  by?: string;
  values: KnownValue[];
  said: string[];
  source: { title: string; lang: string } | null;
  /** Sentences nearest to the question, for the model to read. */
  near?: string[];
  sure: number;
}
export interface Told {
  answer: Answer;
  /** Only close to the question. */
  near?: boolean;
  /** The part of the question that it answers. */
  asked?: string;
  places: Place[];
  /** What was spoken of, for "and how large is it?". */
  about?: number;
}

/** What was spoken of last. */
let before: { id: number; at: number } | null = null;
export const forget = () => void (before = null);
/** "It", "there": the subject was named before. */
const PRONOUN = /(?<!\p{L})(?:он|она|оно|они|его|ее|её|их|нем|нём|ней|нее|неё|него|этот|эта|это|там|оның|ол|онда|сол|it|its|he|she|his|her|they|their|there)(?!\p{L})/iu;

export async function askKnow(text: string, d: Pick<Doing, 'lang' | 'signal'>, about?: number | null): Promise<Known | null> {
  const last = about ?? (before && Date.now() - before.at < 10 * 60_000 && PRONOUN.test(text) ? before.id : null);
  const r = await api<{ known: Known | null }>('/assistant/know', { method: 'POST', body: { text: text.slice(0, 300), lang: tongue(text, d.lang), ...(last !== null && { before: last }) }, signal: d.signal }).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  return r?.known && typeof r.known.is === 'string' && r.known.subject ? r.known : null;
}

const CLASS: Record<string, string> = { land: 'country', town: 'city', mountain: 'peak', volcano: 'volcano', river: 'river', lake: 'lake', island: 'island', sea: 'sea', desert: 'desert', waterfall: 'waterfall', building: 'building' };
const placeOf = (s: { name: string; at?: LngLat | null }, kind = ''): Place | null => {
  if (!s.at) return null;
  const cls = kind.split(' ').map((k) => CLASS[k]).find(Boolean) ?? 'place';
  // What is large is seen from afar.
  const half = { country: 6, sea: 6, desert: 5, river: 5, island: 2, lake: 1 }[cls];
  const [x, y] = s.at;
  return { name: s.name, at: s.at, class: cls === 'country' ? 'region' : cls, bounds: half ? [x - half, Math.max(-80, y - half), x + half, Math.min(80, y + half)] : null, land: null };
};

const great = (s: string) => (s ? s[0]!.toUpperCase() + s.slice(1) : s);
/** A day of an encyclopedia; the first of January says only the year. */
function dateOf(v: string, lang: Language): string {
  const m = /^(-?\d+)-(\d\d)-(\d\d)/.exec(v);
  if (!m) return v;
  const year = Number(m[1]);
  const bc = { ru: 'до н. э.', kk: 'б.з.д.', en: 'BC' }[lang];
  if (year < 0) return `${-year} ${bc}`;
  if ((m[2] === '01' && m[3] === '01') || m[2] === '00') return String(year);
  const date = new Date(0);
  date.setUTCFullYear(year, Number(m[2]) - 1, Number(m[3]));
  return new Intl.DateTimeFormat(lang === 'kk' ? 'ru' : lang, { day: 'numeric', month: lang === 'kk' ? '2-digit' : 'long', year: 'numeric', timeZone: 'UTC' }).format(date);
}
const AREA = { ru: 'км²', kk: 'км²', en: 'km²' };
/** Numbers of the base are in metres. */
function amount(v: number, by: string, lang: Language): string {
  const u = t().units;
  if (by === 'area' || by === 'P2046') return `${num(lang, v / 1e6, v < 1e7 ? 2 : 0)}\u00A0${AREA[lang]}`;
  if (by === 'population' || by === 'P1082') return num(lang, Math.round(v));
  if (by === 'length' || by === 'P2043') return makeFormat(lang, u).distance(v);
  return `${num(lang, v, v < 100 && !Number.isInteger(v) ? 1 : 0)}\u00A0${u.m}`;
}
const wordsOf = (v: KnownValue, by: string, lang: Language) => v.name ?? (typeof v.value === 'number' ? amount(v.value, by, lang) : typeof v.value === 'string' ? dateOf(v.value, lang) : '');

/** A question in Kazakh is answered from Kazakh articles, whatever the language of the map: its words are not in the others. */
export const tongue = (text: string, lang: Language): Language => (/[әғқңөұүһі]|(?<!\p{L})(?:неге|неше|неден|немен|туралы|деген не|болады ма|бар ма)(?!\p{L})/iu.test(text) ? 'kk' : lang);

/** Fewer than a page: the whole sentences that fit. */
const brief = (said: readonly string[], most = 620) => {
  let out = '';
  for (const s of said) {
    if (out && out.length + s.length > most) break;
    out += (out && ' ') + s;
  }
  return out.length > most * 1.6 ? `${out.slice(0, most * 1.5).replace(/\s+\S*$/, '')} …` : out;
};

export function tell(k: Known, lang: Language): Told {
  const w = knowDict[lang];
  const name = great(k.subject.name);
  const text = brief(k.said);
  const facts = k.values.length > 0;
  const note = [k.source && text && w.wiki(k.source.title), facts && w.facts].filter(Boolean).join('. ');
  const how = { sources: [{ name: note || w.facts }], method: w.how, limits: w.limits };
  const self = placeOf(k.subject, k.subject.kind);
  const row = (v: KnownValue, value: string) => ({ name: great(v.name ?? value), value: v.name ? value : '', ...(v.at && v.name && { place: placeOf({ name: v.name, at: v.at })! }) });
  const about = k.subject.about ? great(k.subject.about) : '';
  const done = (title: string, rows: Answer['rows'] = [], places: (Place | null)[] = [self], words = text): Told => ({ answer: { title, text: words, rows, note, how }, places: places.filter((p) => p !== null), about: k.subject.id });
  if (k.is === 'greatest') {
    const by = k.by ?? '';
    const [first] = k.values;
    return done(`${great(first?.name ?? name)}: ${w.rank[by] ?? ''} ${wordsOf({ value: first?.value }, by, lang)}`, k.values.map((v) => row(v, wordsOf({ value: v.value }, by, lang))));
  }
  if (k.is === 'sights') return done(w.sights(name), k.values.map((v) => row(v, typeof v.value === 'string' ? v.value : '')), [self], w.sightsText);
  if (k.is === 'members') return done(w.members(num(lang, k.values.length), name), k.values.map((v) => row(v, '')));
  if (k.is === 'million') return done(w.million(num(lang, k.values.length), name), k.values.map((v) => row(v, wordsOf({ value: v.value }, k.by ?? '', lang))));
  if (k.is === 'where') {
    const inside = k.values.map((v) => v.name).filter((n) => n && great(n) !== name).join(', ');
    return done(`${name}${inside ? `: ${inside}` : ''}`);
  }
  if (k.is in w.rel && facts) {
    const list = k.values.map((v) => wordsOf(v, k.is, lang)).filter(Boolean);
    const rel = k.is === 'founded' && k.subject.kind?.includes('building') ? w.begun : (list.length > 1 && w.many[k.is]) || w.rel[k.is];
    // "Founded 172 years ago".
    const year = k.is === 'founded' && typeof k.values[0]?.value === 'string' ? Number.parseInt(k.values[0].value, 10) : null;
    const ago = year && year > 0 ? w.years(num(lang, new Date().getFullYear() - year)) : '';
    const rows = k.values.length > 2 ? k.values.map((v) => row(v, '')) : [];
    const there = k.is === 'capital' && k.values[0]?.at ? [placeOf({ name: k.values[0].name!, at: k.values[0].at }, 'town')] : [self];
    return done(`${name}: ${rel} — ${list.slice(0, 6).join(', ')}`, rows, there, [ago && `${great(ago)}.`, text].filter(Boolean).join(' '));
  }
  if (k.is === 'near') return done(w.near(name), [], [self], text || about);
  return done(name, [], [self], text || about);
}

/** It was told: what it was about is remembered. */
export async function carryTold(told: Told, d: Doing): Promise<void> {
  if (told.about) before = { id: told.about, at: Date.now() };
  d.answer(told.answer);
  if (told.places.length) await d.tour(told.places.slice(0, 1), null);
}

/** Words of the model; `from`: it may take them only from there. `null`: it has nothing to say. */
/** The model read the article and did not find it there: that is no answer. */
const UNSAID = /(?:нет (?:\p{L}+ )?(?:информации|данных|сведений|упоминани|ответа)|не (?:указан|упомина|содержит|говорится|сказано|привед|отвечает)|ақпарат жоқ|мәлімет жоқ|айтылмаған|көрсетілмеген|(?:no|not) (?:\p{L}+ )?(?:information|mention|specified|stated|provided)|does(?:n't| not) (?:\p{L}+ )?(?:say|mention|contain|provide|answer|include|specify))/iu;
/** Names and numbers that the model says are in what it was given: it likes to add its own. */
export function grounded(said: string, given: string, asked = ''): boolean {
  const low = given.toLowerCase().replace(/ё/g, 'е');
  const flat = low.replace(/[\s\u00a0\u202f]/g, '');
  const numbers = said.replace(/(\d)[\s\u00a0\u202f](?=\d{3}(?!\d))/g, '$1').match(/\d+(?:[.,]\d+)?/g) ?? [];
  // The first word of a sentence is great anyway.
  const names = [...said.matchAll(/(?<![.!?…]\s|^|["«(\p{L}-])\p{Lu}[\p{L}]{2,}/gu)].map((m) => m[0].toLowerCase().replace(/ё/g, 'е'));
  const stem = (w: string) => w.slice(0, Math.max(3, Math.min(w.length - 2, 6)));
  // Put together from sentences that speak of different things it is not true, though every word is there.
  const own = given.split(/\[[^\]]+\] /).flatMap((part) => part.split(/(?<=[.!?])\s+(?=\p{Lu}|\d|«)/u).map((x, i, all) => `${x} ${all[i + 1] ?? ''}`.toLowerCase().replace(/ё/g, 'е')));
  const together = said.split(/(?<=[.!?])\s+(?=\p{Lu})/u).every((one) => {
    const has = [...one.matchAll(/(?<![.!?…]\s|^|["«(\p{L}-])\p{Lu}[\p{L}]{2,}/gu)].map((m) => stem(m[0].toLowerCase().replace(/ё/g, 'е'))).filter((x) => !asked.toLowerCase().replace(/ё/g, 'е').includes(x));
    const marks = [...has, ...(one.replace(/(\d)[\s\u00a0\u202f](?=\d{3}(?!\d))/g, '$1').match(/\d+(?:[.,]\d+)?/g) ?? [])];
    return marks.length < 2 || own.some((x) => marks.every((m) => x.includes(m) || x.replace(/[\s\u00a0\u202f]/g, '').includes(m)));
  });
  return together && numbers.every((n) => flat.includes(n) || flat.includes(n.replace('.', ','))) && names.every((w) => low.includes(stem(w)));
}
export async function askModel(text: string, d: Pick<Doing, 'lang' | 'signal'>, from?: string): Promise<string | null> {
  const lang = /[әғқңөұүһі]/i.test(text) ? 'kk' : /[а-яё]/i.test(text) ? 'ru' : 'en';
  const r = await api<{ answer: unknown }>('/assistant/answer', { method: 'POST', body: { text: text.slice(0, 300), lang, free: true, ...(from && { from: from.slice(0, 2900) }) }, signal: d.signal }).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
  return typeof r?.answer === 'string' && r.answer && !/^\s*\?/.test(r.answer) && !UNSAID.test(r.answer.slice(0, 160)) && (!from || grounded(r.answer, `${from} ${text}`, text)) ? r.answer : null;
}

// ------------------------------------------------------------- which are such --
const w = (list: string) => new RegExp(`(?<!\\p{L})(?:${list})`, 'iu');
/** What the encyclopedia knows and the map does not. */
const ITS = w(
  [
    'столиц\\p{L}*(?!\\p{L})(?!.*(?:погод|маршрут|дорог|доехать))|площад(?:ь|и|ью)(?!\\p{L})|валют\\p{L}*|на как(?:ом|их) язык|язык\\p{L}* говор|официальн\\p{L}* язык|гранич\\p{L}*|сосед(?:и|ей|ями|ние|них) (?:стран|у|с)|президент|король|королева|монарх|премьер|глав[аы] (?:государств|правительств)|мэр(?!\\p{L})|аким(?!\\p{L})|омыва|впада\\p{L}+',
    'основан\\p{L}*|основал|построен\\p{L}*|построил\\p{L}*|возник(?!н)|кто так(?:ой|ая|ие)|кто был\\p{L}*|кто (?:открыл|придумал|изобр[её]л|написал)|родил\\p{L}*|умер(?:ла|ли)?(?!\\p{L})|в честь (?:кого|чего)|почему .{0,30}назыв|почему .{0,30}назван|глубина|какой глубины|протяж[её]нност|длина реки|какой длины|какие реки|какая река|чем (?:\\p{L}+ )?(?:знаменит|известен|известна|славится|интересен)|в какой стране|на каком континенте|телефонн\\p{L}* код|откуда (?:взялось )?название',
    'елорда|астанасы|валюта|ақшасы|қай тілде|шектес|шекаралас|президенті|кім болған|кім(?=\\?)|туған|қай елде|тереңдігі|ұзындығы|несімен|құйяды|негізі қалан',
    'capital(?: city)? of|currency|what language|official language|border(?:s|ing) |president of|king of|queen of|prime minister|founded|who (?:is|was|built|discovered|wrote|invented)|born|named after|how (?:deep|long) is|which country|what country|famous for|known for',
  ].join('|'),
);
/** Of the most: what the lists of the map do not have. */
const MOST = /(?:сам(?:ый|ая|ое|ые|ую|ого|ой)|ең|most|\p{L}+est)(?!\p{L}).*(?:озер|озёр|река|реки|реку|остров|мор[еяь]|водопад|пустын|здани|небоскр|башн|гор[аыу](?!\p{L})|вершин|стран|көл|өзен|арал|теңіз|сарқырама|шөл|ғимарат|таул?|lake|river|island|sea|waterfall|desert|building|tower|mountain|country)|(?<!\p{L})(?:озеро|река|остров|море|водопад|пустыня|здание|башня|гора|вершина|страна)\s+(?:\p{L}+\s+)?сам(?:ый|ая|ое)(?!\p{L})/iu;
/** These are of the moment, or orders to the map. */
const NOW = w('погод\\p{L}*|прогноз|дожд\\p{L}*|снег\\p{L}*|ветер|ветр\\p{L}+|температур\\p{L}*|градус|холодн\\p{L}*|жарк\\p{L}*|т[её]пл\\p{L}*|пожар\\p{L}*|землетряс\\p{L}*|вулкан\\p{L}*|самол[её]т\\p{L}*|маршрут|отч[её]т|сравни|безопасн\\p{L}*|опасн\\p{L}*|ближайш\\p{L}*|рядом|богат\\p{L}*|бедн\\p{L}*|населен\\p{L}*|густо\\p{L}*|людей|мои|мой|моя|мою|моего|моём|файл|таблиц\\p{L}*|участ\\p{L}+|ауа райы|жер сілкін\\p{L}*|өрт\\p{L}*|есеп|маршрут|суық|ыстық|халқ\\p{L}*|халық\\p{L}*|weather|forecast|rain|snow|wind|temperature|cold\\p{L}*|hot\\p{L}*|warm\\p{L}*|fires?|quakes?|earthquakes?|volcano\\p{L}*|route|report|compare|safe|nearest|near me|richest|poorest|population|my');
export const isKnowledge = (text: string) => /^Достопримечательности: /.test(text) || (ITS.test(text) || MOST.test(text)) && !NOW.test(text);
/** Of life, people and history of a place: the map has the place and not the answer. */
const DEEP = w('(?:где|в каких странах) (?:живут|живет|живёт|обита\\p{L}+|вод[яи]тся|растут|раст[её]т|добыва\\p{L}+|выращива\\p{L}+)(?! (?:сейчас )?(?:людей|сам|больше|меньше))|какие (?:животн|звер|птиц|растени|народ|национальност|этнос|языки)\\p{L}*|через (?:какие|какой)|протека\\p{L}+|едят|национальн\\p{L}+ (?:еда|кухн|блюд)\\p{L}*|традиционн\\p{L}+ (?:еда|кухн|блюд)\\p{L}*|экспортиру\\p{L}+|импортиру\\p{L}+|зарабатыва\\p{L}+|вход[яи]т в|состоит из|независим\\p{L}*|перенесли|жив[уе]т ли|(?:что|какие .{0,20}) (?:выращива|производ)\\p{L}+|кто (?:первы[йм]|открыл|изобр[её]л)|сколько .{0,30}(?:осталось|островов)|(?:where do|what) .{0,30}(?:live|eat|export)' +
  '|(?:қайда|қай жерде|қай елде) .{0,20}(?:мекенде|тіршілік|өседі|өмір сүр|кездес)\\p{L}*|қандай (?:жануар|аң|құс|балық|өсімдік|халық|ұлт|дін|тіл)\\p{L}*|қандай өзен\\p{L}*(?= ағ)|не (?:жейді|ішеді|экспортта|импортта|өсір|өндір)\\p{L}*|ұлттық (?:тағам|ас)\\p{L}*|тәуелсізд\\p{L}+|кім (?:ашты|ашқан|ойлап|салдыр|салды|салған|жазған|негізін)\\p{L}*|(?:тартылып|батып) жатыр');
export const isDeep = (text: string) => DEEP.test(text) && asks(text) && !/(?<!\p{L})(?:рядом|ближайш|поесть|near me|nearest)/iu.test(text);
/** Said as a wish to know, with or without a question mark. */
export const asks = (text: string) => /\?|^\s*(?:кто|что|чем|где|куда|откуда|когда|почему|зачем|как|какой|какая|какое|какие|каких|сколько|можно|нужн|есть ли|будет ли|стоит ли|правда|расскажи|объясни|подскажи|посоветуй|скажи|опиши|чей|кім|не|қай|қашан|неге|қалай|қандай|қанша|неше|айтшы|who|what|where|when|why|how|which|is|are|can|could|do|does|did|should|will|tell|explain|describe|suggest|recommend)(?!\p{L})/iu.test(text);

/** Sentences of several articles come as "[Title] words": the words apart, and what they are from. */
const titles = (near: readonly string[]) => [...new Set(near.flatMap((x) => /^\[([^\]]+)\] /.exec(x)?.[1] ?? []))];
const wikis = (near: readonly string[], w: { wiki(t: string): string }) => titles(near).slice(0, 4).map(w.wiki).join(' ');
/** The last to be asked: the encyclopedia, then the model. Only without both there is no answer. */
export async function answerLast(d: Doing, known: Known | null | undefined = undefined): Promise<Told> {
  const k = known === undefined ? await askKnow(d.text, d) : known;
  const lang = tongue(d.text, d.lang);
  const words = knowDict[lang];
  if (k && k.sure >= 0.95) return tell(k, lang);
  // What the encyclopedia says itself is better than its retelling.
  // So are its dates and numbers.
  if (k?.is === 'found' && k.sure >= 0.78) return tell(k, lang);
  if (k?.said.length) {
    // What was found by words may be about something else: the model answers from the article or says that it is not there.
    const from = k.near?.length ? k.near : k.said;
    // In Kazakh the small model makes no sense: only articles speak.
    const said = lang === 'kk' ? null : await askModel(d.text, d, from.join(' '));
    if (said) {
      const told = tell({ ...k, is: 'found' }, lang);
      // Its words can be compared with the article.
      const quote = k.is === 'found' && k.source ? { title: words.quote, text: told.answer.text, note: words.wiki(k.source.title) } : null;
      return { ...told, answer: { ...told.answer, title: great(k.subject.name), text: said, note: wikis(from, words) || told.answer.note, model: true, ...(quote && { more: [quote] }) } };
    }
    // By heart the small model is wrong too often: what is known of the subject is better than its guess.
    if (k.sure >= 0.3) {
      // A sentence that has the words and looks like an answer is one.
      const found = k.is === 'found' && k.sure >= 0.75;
      return { ...tell({ ...k, is: found ? 'found' : 'near' }, lang), near: !found };
    }
  }
  const said = lang === 'kk' ? null : await askModel(d.text, d);
  if (said) return { answer: { title: d.text, text: said, model: true }, places: [] };
  return { answer: { title: words.noAnswer, text: `${words.noAnswerText} ${answersDict[lang].cannot.text}` }, places: [], near: true };
}
