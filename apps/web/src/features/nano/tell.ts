import type { Language } from '@jafari/maps';
import { answersDict } from '../../i18n/nano-answers';
import { knowDict } from '../../i18n/nano-know';
import { t } from '../../i18n';
import { makeFormat } from '../../i18n/quantities';
import { getRoute, isAbort } from '../../lib/api';
import { datasets } from '../../lib/data';
import { answerTo, placeOf } from './answers';
import { factsOf, factText, type Place } from './facts';
import { answerLast, askKnow, asks, carryTold, isDeep, isKnowledge, tell, tongue, type Told } from './know';
import { type Plan, readSimply, seen, topicOf } from './plan';
import { continentIn, nameIn, readQuestionText } from './questions';
import { readQuick, sayQuick } from './quick';
import type { Answer, Doing, Reader } from './turns';

/*
 * Every question is answered in words, and each part of it. What the map measures comes first, then the encyclopedia of the server, then the model
 * with its mark; a place that is only flown to is not an answer.
 */

const names = (text: string) => [...new Set(seen(text).map((x) => x.name))];
/** What begins a question of its own. */
const BEGINS = '(?:котор(?:ый|ая|ое|ые|ого)|во сколько|далеко ли|долго ли|много ли|правда ли|чей|чья|чьи|какой|какая|какое|какие|каков[аоы]?|сколько|где|куда|откуда|когда|кто|что|чем|как|почему|зачем|на каком|в каком|можно ли|нужен ли|нужна ли|нужно ли|стоит ли|есть ли|будет ли|открыт[аоы]? ли|опасно ли|безопасно ли|қандай|қанша|неше|қайда|қашан|кім|неге|қалай|қай|what|which|how|where|when|who|why|is it|is there|are there|can i|should i|do i|does it)';
/** After a comma alone: "where" and "which" may only go on about the same. */
const PLAIN = '(?:какой|какая|какое|какие|каков[аоы]?|сколько|қандай|қанша|неше|how many|how much|what is|what are)';
/** In Kazakh the word that asks is not the first. */
const KK = '\\s*,?\\s+(?:және|ал|әрі)\\s+(?=.*(?<!\\p{L})(?:қанша|қандай|неше|қайда|қашан|кім|қалай|неге|ма|ме|ба|бе|па|пе)(?!\\p{L}))';
const CUT = new RegExp(`${KK}|\\s*,\\s+(?=${PLAIN}(?!\\p{L}))|\\s*[,;?.]?\\s+(?:(?:а также|а ещё|а еще|и ещё|и еще|и|а|also|and|және|ал|әрі)\\s+)(?=${BEGINS}(?!\\p{L}))|\\s*[?;]\\s+(?=${BEGINS}(?!\\p{L}))`, 'iu');
const ASKING = new RegExp(`(?<!\\p{L})(?:${BEGINS}|ма|ме|ба|бе|па|пе)(?!\\p{L})`, 'iu');
const IT = /(^|\s)(?:он|она|оно|они|it)(?!\p{L})/iu;
/** What the first part has found: "the highest mountain, and where is it"; of a capital, only "it" is the town and "there" is the country. */
function foundIn(asked: string, rest: string, told: Told): string | undefined {
  const { title } = told.answer;
  if (told.near) return undefined;
  if (/(?<!\p{L})(?:сам(?:ый|ая|ое|ые)|ең|most|\p{L}{3,}est)(?!\p{L})/iu.test(asked)) return title.split(': ')[0];
  return /столиц|capital|астанасы/iu.test(asked) && (IT.test(rest) || /погод|час|врем|посмотреть|weather|time|see/iu.test(rest)) ? title.split(' — ')[1] : undefined;
}
const THERE = /(?<!\p{L})(?:там|туда|оттуда|у (?:него|неё|нее|них)|в (?:нём|нем|ней)|(?:он|она|оно|они)(?= (?:находи|располож|стоит|сейчас|есть))|его|её|ее|онда|оның|ол жерде|of it)(?!\p{L})/giu;
const THEY = /(?<!\p{L})(?:он|она|оно|они|их|него|неё|нее|них|онда|олар|they|them|it|there)(?!\p{L})/iu;
/** "And which is the largest": of what is said in the first part. */
const WHICH = /(?<!\p{L})(?:сам(?:ый|ая|ое|ые)\s+\p{L}+|(?:the )?(?:\p{L}{3,}est|most \p{L}+)|ең\s+\p{L}+)$/iu;
const BETWEEN = /(?<!\p{L})(?:между ними|арасында|between them)(?!\p{L})/iu;

/** Two or three questions of one phrase, each with the place it is about; `null`: there is one. */
export function partsOf(text: string, it?: string): string[] | null {
  const parts: string[] = [];
  let rest = text.trim();
  for (let i = 0; i < 2; i++) {
    const m = CUT.exec(rest);
    if (!m || m.index < 6) break;
    parts.push(rest.slice(0, m.index));
    rest = rest.slice(m.index + m[0].length);
  }
  parts.push(rest);
  if (parts.length < 2 || parts.some((p) => p.trim().split(/\s+/).length < 2) || !ASKING.test(parts[0]!) || !(asks(parts[0]!) || /[әғқңөұүһі]/iu.test(parts[0]!))) return null;
  const first = names(parts[0]!);
  // "There" is where the way ends.
  const place = it ?? first.at(-1) ?? /(?<=\p{L}\s)\p{Lu}[\p{L}-]+(?:\s\p{Lu}[\p{L}-]+)*/u.exec(parts[0]!)?.[0] ?? null;
  if (!place && parts.slice(1).some((p) => !names(p).length && THEY.test(p))) return null;
  // "Which countries border it and what is ..." is one subject; a choice of two towns is not cut in the middle.
  return parts.map((p, i) => {
    const s = p.replace(/[?!.,\s]+$/, '');
    if (!i) return `${s}?`;
    if (BETWEEN.test(s) && first.length > 1) return /дорог|жол|road|drive|ехать/iu.test(s) ? `Маршрут на машине ${first[0]} — ${first[1]}` : `${s.replace(BETWEEN, '')} ${first[0]} — ${first[1]}?`;
    if (WHICH.test(s) && !names(s).length) return text;
    if (names(s).length || !place) return `${place ? s.replace(IT, `$1${place}`) : s}?`;
    if (first.length > 1 && /ехать|жол(?!да)|drive|дорог/iu.test(s)) return `Маршрут на машине ${first[0]} — ${first.at(-1)}`;
    return `${s.replace(/(?<!\p{L})there(?!\p{L})/iu, `in ${place}`).replace(THERE, '').replace(/\s+/g, ' ').trim()}${s.includes('there') ? '' : ` — ${place}`}?`;
  });
}

export const MONTHS = ['янв|қаңтар|jan', 'фев|ақпан|feb', 'март|наурыз|march', 'апр|сәуір|apr', 'ма[йея](?!\\p{L})|мамыр|may(?!\\p{L})', 'июн|маусым|june', 'июл|шілде|july', 'авг|тамыз|aug', 'сент|қыркүйек|sept', 'окт|қазан(?!\\p{L})|oct', 'нояб|қараша|nov', 'дек|желтоқсан|dec'].map((m) => new RegExp(`(?<!\\p{L})(?:${m})`, 'iu'));
const TRIP = /(?<!\p{L})(?:куда|где|қайда|where)(?!\p{L}).*(?:поехать|отдых|отдохнуть|слетать|полететь|отпуск|демал|holiday|vacation|to go|travel).*(?:тепл|жар|жылы|ыстық|warm|hot)|(?<!\p{L})(?:где|куда)(?!\p{L}).{0,30}тепл.*(?:отдых|поехать|отпуск)/iu;
const SEE = /(?<!\p{L})(?:что (?:можно |стоит |интересного )?(?:по)?смотреть|что посетить|куда сходить|не көруге|нені көру|what (?:to|can i|should i) (?:see|visit)|things to (?:see|do))(?!\p{L})/iu;
/** The same question in the words that the map answers with its own data. */
/** Slips of the hand in the words that matter most. */
export const unslipped = (text: string) => text.replace(/земл[еи]тр[еия]с/giu, (w) => (w[0] === 'З' ? 'Землетряс' : 'землетряс')).replace(/(?<!\p{L})ск[оа]лк[оа](?!\p{L})/giu, 'сколько');
export function reworded(text: string): string {
  if (/(?<!\p{L})(?:перв\p{L}+|first|бірінші|алғаш\p{L}*).{0,30}(?:космос|space|ғарыш)|(?:космос|space|ғарыш\p{L}*).{0,20}(?:перв\p{L}+|first|алғаш\p{L}*|бірінші)/iu.test(text) && /(?<!\p{L})(?:кто|who|кім)(?!\p{L})/iu.test(text) && !/женщин|woman|әйел|выш[её]л|walk|луну|moon|казах|қазақ/iu.test(text)) return /[әғқңөұүһі]/i.test(text) ? 'Юрий Гагарин кім?' : /[а-яё]/i.test(text) ? 'Кто такой Юрий Гагарин?' : 'Who is Yuri Gagarin?';
  if (/(?<!\p{L})(?:лун[уеы]|moon|айға)(?!\p{L})/iu.test(text) && /(?<!\p{L})(?:перв\p{L}+|first|алғаш\p{L}*|бірінші)/iu.test(text) && /(?<!\p{L})(?:кто|who|кім)(?!\p{L})/iu.test(text) && !/женщин|woman|әйел|втор|second/iu.test(text)) return /[әғқңөұүһі]/i.test(text) ? 'Нил Армстронг кім?' : /[а-яё]/i.test(text) ? 'Кто такой Нил Армстронг?' : 'Who is Neil Armstrong?';
  if (TRIP.test(text)) {
    // Of another season the weather of today says nothing.
    const month = MONTHS.findIndex((m) => m.test(text));
    const now = new Date().getMonth();
    if (month < 0 || [0, 1, 11].includes((month - now + 12) % 12)) return 'Где сейчас самое жаркое место на планете?';
  }
  const cold = /(?<!\p{L})(?:стран|мест|город)\p{L}* (?:сейчас )?сам\p{L}+ (холодн|ж[ао]рк|т[её]пл)|(?<!\p{L})сам\p{L}+ (холодн|ж[ао]рк|т[её]пл)\p{L}* (?:стран|мест|город)|(?<!\p{L})(?:the )?(coldest|hottest|warmest) (?:country|place|city)|(?<!\p{L})ең (суық|ыстық) (?:ел|жер|қала)/iu.exec(text);
  if (cold && !names(text).length) return /холодн|coldest|суық/iu.test(cold[0]) ? 'Где сейчас самое холодное место?' : 'Где сейчас самое жаркое место на планете?';
  // The hours are a part of every answer about a place nearby.
  const open = text.replace(/\s*,?\s+(?:и|а|and)\s+(?:(?:открыт|работа)\p{L}* ли(?: (?:он[аои]?|сейчас))*|is it open(?: now)?)\s*\?*$/iu, '?');
  if (open !== text) return open;
  const [place, second] = names(text);
  if (place && /(?<!\p{L})(?:как(?:ие|ая)|что за|қандай|which|what)\s+(?:рек[аи]|өзен\p{L}*|rivers?)(?!\p{L})/iu.test(text) && !/сам|ең|est(?!\p{L})/iu.test(text)) return `Реки рядом с ${place}`;
  if (place && second && names(text).length === 2 && /(?<!\p{L})(?:какой|что|который|қай|қайсысы|which|what)(?!\p{L}).*(?:больше|крупнее|үлкен|bigger|larger)/iu.test(text) && !/площад|аумағ|area/iu.test(text)) return `Сравни население ${place} и ${second}`;
  return place && SEE.test(text) && !/(?<!\p{L})(?:как|how|қалай)(?!\p{L})/iu.test(text) ? `Достопримечательности: ${place}` : text;
}

const THINGS = /^\s*(?:а |ну )?(?:чем (?:опас|полез|отлич|пита)|из чего|кто (?:написал|построил|изобр|открыл|придумал|создал|нарисовал|основал)|кем (?:был|построен|написан)|как (?:образу|возника|появ|работа|устро)|что (?:едят|выращ|произв)|who (?:wrote|built|invented|discovered|painted|founded)|what is .{3,40} made of|how (?:do|does|did|are|is) .{3,40} (?:form|made|work)|неден (?:тұрады|жасал)|кім (?:жазған|салған|ойлап))/iu;
const JOKE = /(?<!\p{L})(?:анекдот|шутк|пошути|стих(?!и)|загадк|сказк|әзіл|жұмбақ|өлең|joke|riddle|poem)/iu;
const PLANETS = /(?<!\p{L})(?:меркури[йяюе]|венер[аыуе]|марс[аеу]?|юпитер\p{L}*|сатурн\p{L}*|нептун\p{L}*|плутон\p{L}*|шолпан|қызылжұлдыз|jupiter|saturn|mars|venus|neptune|pluto|mercury)(?!\p{L})/iu;
const PEOPLE = /(?<!\p{L})(?:(?:сколько|қанша|how many).{0,14}(?:людей|человек|жителей|народу|адам|халық|people)|населени\p{L}*|халқы|population)/iu;
const EVENTS = new Set(['fires', 'quakes', 'volcanoes', 'storms']);
const COUNTED = new Set(['airports', 'power', 'heritage', 'cameras', 'glaciers', 'satellites']);
const SKIES = new Set<string>(['weather', 'temperature', 'rain', 'wind', 'snow', 'clouds']);

/** A doer that shows nothing and only keeps what was said. */
function listener(d: Doing, text: string) {
  const got: { answer: Answer | null; places: Place[]; plan: Plan | null } = { answer: null, places: [], plan: null };
  const quiet: Doing = {
    ...d, text,
    answer: (a) => void (got.answer = a),
    tour: async (p) => void (got.places = [...p]),
    run: async (plan, known) => {
      got.plan = plan;
      got.places = (known ?? []).flatMap((p) => p ?? []);
    },
    stage: async (p) => void (p && (got.places = [p])),
    story: async (load) => {
      const chapters = await load;
      const said = chapters.map((c) => c.say).filter(Boolean).slice(0, 3).join(' ');
      if (said && chapters[0]) got.answer = { title: chapters[0].title, text: said, note: chapters[0].note };
      got.places = chapters.flatMap((c) => c.place ?? []).slice(0, 1);
    },
    keep() {}, fail() {}, say() {}, steps() {}, lasting() {},
    move: async () => {}, light: async () => {}, again: async () => {}, go: async () => {},
  };
  return { got, quiet };
}

const great = (s: string) => s.replace(/^\p{L}/u, (c) => c.toUpperCase());
/** What a topic with a place says of itself, as an answer. */
async function ofPlan(plan: Plan, d: Doing): Promise<void> {
  const where = plan.places[0] ?? null;
  const { topic } = plan;
  if (plan.do === 'route' && plan.places.length > 1) {
    const ends = await Promise.all(plan.places.slice(0, 2).map((n) => placeOf(n, d)));
    const r = await getRoute({ profile: 'car', points: ends.map((p) => p.at), alternatives: 0, lang: d.lang, avoid: [] }, datasets.get().current?.id ?? '', d.signal).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
    const way = r?.routes[0];
    if (!way) return answerTo({ is: 'far', names: plan.places.slice(0, 2) }, d);
    const f = makeFormat(d.lang, t().units);
    d.answer({ title: `${ends.map((p) => p.name).join(' — ')}: ${f.distance(way.distance)}`, text: knowDict[d.lang].byCar(f.duration(way.duration)), note: '© OpenStreetMap' });
    return d.tour(ends, null);
  }
  if (plan.do === 'compare' && topic === 'population' && plan.places.length > 1) {
    let note: string | undefined;
    const rows: { name: string; value: string; place?: Place }[] = [];
    for (const p of plan.places) {
      const { got, quiet } = listener(d, d.text);
      await answerTo({ is: 'people', where: p }, quiet);
      const heard = got.answer as Answer | null;
      const said = heard?.title.split(': ');
      note ??= heard?.note;
      if (said?.[1]) rows.push({ name: said[0]!, value: said.slice(1).join(': '), ...(got.places[0] && { place: got.places[0] }) });
    }
    const count = (v: string) => Number(v.replace(/[^\d,]/g, '').replace(',', '.'));
    rows.sort((a, b) => count(b.value) - count(a.value));
    if (rows.length > 1) d.answer({ title: knowDict[d.lang].bigger(rows[0]!.name, rows[0]!.value), text: '', rows, note });
    return;
  }
  if (topic && EVENTS.has(topic)) return answerTo(topic === 'quakes' && !/сколько|қанша|how many/iu.test(d.text) ? { is: 'quake', where, days: /сегодня|бүгін|today/iu.test(d.text) ? 1 : 30, n: 1 } : { is: 'count', topic, where }, d);
  if (topic && COUNTED.has(topic)) return answerTo({ is: 'count', topic, where }, d);
  if (topic && SKIES.has(topic) && where) return answerTo({ is: 'weather', where, day: /послезавтра|бүрсігүні/iu.test(d.text) ? 2 : /завтра|ертең|tomorrow/iu.test(d.text) ? 1 : 0, about: topic === 'rain' || topic === 'snow' || topic === 'wind' || topic === 'temperature' ? topic : 'all' }, d);
  if (topic === 'population' && where) return answerTo({ is: 'people', where }, d);
}

/** One question to its answer, without the map. `readers`: those of the map, in their order. */
async function answerOne(asked: string, d: Doing, readers: readonly Reader[], whole = false): Promise<Told | null> {
  const text = reworded(asked);
  if (whole) {
    const k = await askKnow(text, d);
    return answerLast({ ...d, text }, k);
  }
  const quick = readQuick(text, names(text), nameIn);
  const { got, quiet } = listener(d, text);
  if (quick) {
    const said = await sayQuick(quick, quiet, (n) => placeOf(n, d)).catch((e) => (isAbort(e) ? Promise.reject(e) : null));
    if (said) return { answer: said.answer, places: said.places ?? [] };
  }
  if (isKnowledge(text)) {
    const k = await askKnow(text, d);
    if (k && k.sure >= 0.95) return tell(k, tongue(d.text, d.lang));
    // "Боровое" is written of as "Бурабай": the map knows both names.
    const [, name] = /^Достопримечательности: (.+)$/.exec(text) ?? [];
    const p = name ? await placeOf(name, d).catch((e) => (isAbort(e) ? Promise.reject(e) : null)) : null;
    const again = p && p.name !== name ? await askKnow(`Достопримечательности: ${p.name}`, d) : null;
    if (again && again.sure >= 0.95) return tell(again, tongue(d.text, d.lang));
  }
  // What the map counts for long is not waited for: the other parts of the question wait too.
  let late: ReturnType<typeof setTimeout> | undefined;
  const slow = new Promise<void>((done) => (late = setTimeout(done, 12_000)));
  const look = async () => {
    for (const r of readers) {
      const does = r(text, d.lang, null);
      if (!does) continue;
      await does(quiet);
      break;
    }
    if (!got.answer) {
      const q = readQuestionText(text);
      if (q && !(q.is === 'why' && !q.id)) await answerTo(q, quiet);
    }
    if (!got.answer) {
      const { plan } = got.plan ? got : readSimply(text);
      if (plan?.topic || plan?.do === 'route') await ofPlan(plan, { ...quiet, text });
    }
  };
  try {
    await Promise.race([look(), slow]);
  } catch (e) {
    if (isAbort(e) || d.signal.aborted) throw e;
  } finally {
    clearTimeout(late);
  }
  // "I do not know" of the map is not the last word.
  if (got.answer && got.answer.title !== answersDict[d.lang].noData.title) return { answer: got.answer, places: got.places };
  return answerLast({ ...d, text });
}

/** Answers what needs no thinking of the model: `null`: it goes on as any request. */
export function readTell(text: string, readers: readonly Reader[]): ((d: Doing) => Promise<boolean>) | null {
  // What is refused is refused at once, and by no other words of it.
  if (readQuestionText(text)?.is === 'danger' || readQuestionText(text)?.is === 'person') return null;
  const parts = partsOf(text);
  if (parts)
    return async (d) => {
      const told: Told[] = [];
      // One after another: the second may speak of what the first has found.
      for (let i = 0; i < parts.length; i++) {
        const it = i === 1 && told[0] ? foundIn(parts[0]!, text.slice(parts[0]!.length), told[0]) : undefined;
        const p = (it && partsOf(text, it)?.[i]) || parts[i]!;
        const t = await answerOne(p, d, readers, p === text).catch((e) => (isAbort(e) || d.signal.aborted ? Promise.reject(e) : null));
        if (t) told.push({ ...t, asked: p === text ? undefined : great(p) });
      }
      // An answer goes before what is only close to it, and of the latter it is said that there is none.
      const sure = told.filter((t) => !t.near);
      const [first, ...more] = sure.length ? [...sure, ...told.filter((t) => t.near).map((t): Told => ({ ...t, answer: { title: t.asked ?? t.answer.title, text: knowDict[d.lang].noAnswerText } }))] : told;
      if (!first) return false;
      // The same said twice is one answer.
      const other = more.filter((m) => m.answer.title !== first.answer.title);
      const places = told.flatMap((t) => t.places).filter((p, i, all) => all.findIndex((x) => x.name === p.name) === i);
      await carryTold({ answer: { ...first.answer, ...(other.length && { more: other.map((m) => m.answer) }) }, places: places.slice(0, 2), about: first.about }, d);
      return true;
    };
  const quick = readQuick(text, names(text), nameIn);
  if (quick)
    return async (d) => {
      const said = await sayQuick(quick, d, (n) => placeOf(n, d));
      if (!said) return false;
      d.answer(said.answer);
      if (said.places?.length) await d.tour(said.places, said.topic ?? null);
      else if (said.topic) await d.run({ do: 'show', places: [], topic: said.topic });
      return true;
    };
  // The map has people of countries and towns; of a continent the encyclopedia knows.
  if (continentIn(text) && names(text).every((n) => continentIn(n)) && PEOPLE.test(text))
    return async (d) => {
      await carryTold(await answerLast(d), d);
      return true;
    };
  if (isDeep(text))
    return async (d) => {
      await carryTold(await answerLast({ ...d, text: /космос|space/iu.test(text) ? reworded(text) : text }), d);
      return true;
    };
  // The encyclopedia tells what a joke is, and not one.
  if (JOKE.test(text))
    return async (d) => {
      await carryTold(await answerLast(d, null), d);
      return true;
    };
  // About things and not about a place of the map: "what are volcanoes dangerous for", "who wrote", "what is it made of".
  // The weather of today is not a climate.
  const climate = /(?<!\p{L})(?:климат|climate)/iu.test(text) && names(text).length === 1;
  if ((climate || ((THINGS.test(text) || PLANETS.test(text)) && !names(text).length)) && !readQuestionText(text)?.is.startsWith('why'))
    return async (d) => {
      await carryTold(await answerLast(d), d);
      return true;
    };
  const other = reworded(text);
  if (other !== text)
    return async (d) => {
      const told = await answerOne(text, d, readers);
      if (told) await carryTold(told, d);
      return !!told;
    };
  if (isKnowledge(text))
    return async (d) => {
      const k = await askKnow(text, d);
      if (!k || k.sure < 0.95) return false;
      await carryTold(tell(k, tongue(d.text, d.lang)), d);
      return true;
    };
  return null;
}

/** A question of which only a plan is left: it is said in words, and shown. `false`: it was no question. */
export async function tellPlan(plan: Plan | null, d: Doing): Promise<boolean> {
  if (!asks(d.text) || (plan?.do === 'report' && /отч[её]т|pdf|есеп|report|презентац|документ/iu.test(d.text)) || plan?.do === 'route' || plan?.do === 'compare') return false;
  const { got, quiet } = listener(d, d.text);
  if (plan?.topic) {
    await ofPlan(plan, quiet).catch((e) => (isAbort(e) || d.signal.aborted ? Promise.reject(e) : null));
    if (got.answer) {
      d.answer(got.answer);
      if (got.places.length) await d.tour(got.places, plan.topic);
      else await d.run({ do: 'show', places: [], topic: plan.topic });
      return true;
    }
    // A layer of the map is the answer to "where"; to the rest it is not.
    if (/^\s*(?:где|покажи|қайда|where|show)/iu.test(d.text) && topicOf(d.text)) return false;
  }
  await carryTold(await answerLast(d), d);
  return true;
}

/** Words of the encyclopedia for "tell me about", over the numbers of the map. */
export async function aboutPlace(p: Place, d: Doing): Promise<Answer | null> {
  const k = await askKnow(d.text, d);
  if (!k || k.sure < 0.95 || !k.said.length) return null;
  const facts = await factsOf(p, d.lang, d.signal).catch(() => []);
  const told = tell(k, tongue(d.text, d.lang)).answer;
  return { ...told, rows: [...(told.rows ?? []), ...facts.map((f) => ({ name: f.label, value: factText(f, d.lang).replace('-', '−') }))] };
}
/** After a refusal of the map: what is asked is still answered, and a place that only the encyclopedia knows is shown. */
export async function tellInstead(text: string, d: Doing): Promise<boolean> {
  if (readQuestionText(text)?.is === 'danger' || readQuestionText(text)?.is === 'person') return false;
  const k = await askKnow(text, d);
  if (k && k.sure >= 0.95) await carryTold(tell(k, tongue(d.text, d.lang)), d);
  else if (asks(text)) await carryTold(await answerLast({ ...d, text }, k), d);
  else return false;
  return true;
}
export const noAnswer = (lang: Language): Answer => ({ title: knowDict[lang].noAnswer, text: knowDict[lang].noAnswerText });
