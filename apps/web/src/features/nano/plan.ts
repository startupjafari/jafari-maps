import type { Language, LngLat } from '@jafari/maps';
import type { NanoDict } from '../../i18n/nano';
import { api, isAbort } from '../../lib/api';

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
  down: boolean;
}

/** Word beginnings in three languages. The first that fits wins: "дожд" before "погод". */
const TOPIC_WORDS: readonly [Topic, RegExp][] = [
  ['quakes', /землетряс|сейсм|жер сілкін|earthquake|quake|seismic/],
  ['volcanoes', /вулкан|жанартау|volcan/],
  ['fires', /пожар|горит|өрт|fire|burn/],
  ['storms', /ураган|тайфун|циклон|дауыл|hurricane|typhoon|cyclone/],
  ['floods', /паводк|наводнен|разлив|тасқын|flood/],
  ['satellites', /спутник|мкс|серік|satellite/],
  ['aircraft', /самол[её]т|авиа|ұшақ|aircraft|plane(?!t)|flights/],
  ['launches', /ракет|космодром|зымыран|rocket|launch/],
  ['airports', /аэропорт|әуежай|airport/],
  ['heritage', /юнеско|наследи|мұра|unesco|heritage/],
  ['glaciers', /ледник|мұздық|glacier/],
  ['power', /электростанц|аэс|гэс|электр станция|power plant|power station/],
  ['night', /ночн\S* огн|түнгі шам|night light/],
  ['cameras', /камер|camera|webcam/],
  ['population', /населени|халық|population/],
  ['air', /воздух|смог|ауа сапас|air quality|smog/],
  ['rain', /дожд|осадк|жауын|жаңбыр|rain|precipitation/],
  ['snow', /снег|снеж|қар(?![а-яё])|snow/],
  ['wind', /ветер|ветр|жел(?![а-яё])|wind/],
  ['clouds', /облач|облак|бұлт|cloud/],
  ['temperature', /температур|жара|мороз|temperature/],
  ['weather', /погод|ауа райы|weather/],
];
const ACTION_WORDS: readonly [Action, RegExp][] = [
  ['report', /отч[её]т|pdf|есеп|report/],
  ['compare', /сравн|салыстыр|compare/],
  ['route', /маршрут|доехать|проехать|жол көрсет|route|directions|drive/],
  ['tour', /экскурси|тур по|провези|саяхат|tour/],
];
/** Words that are not a part of a name. */
const FILLER =
  /^(покажи|показать|покажите|лети|летим|слетай|полетели|открой|найди|где|сейчас|какие|какой|есть|сделай|составь|построй|хочу|посмотреть|увидеть|как|мне|что|и|в|во|на|по|из|от|до|к|над|про|это|этому|месту|место|мир|мира|мире|көрсет|көрсетші|ұш|қайда|қазір|бар|жаса|мен|және|show|me|fly|to|go|find|where|is|are|it|now|in|of|the|on|at|from|and|a|about|make|please|this|place|world|all)$/;

export const topicOf = (text: string): Topic | null => TOPIC_WORDS.find(([, r]) => r.test(text.toLowerCase()))?.[0] ?? null;

/** A name as it may stand in the index: "в Астане" and "Астанада" are both Астана. The word as it is comes first. */
export function forms(name: string): string[] {
  const put = (end: RegExp, ...to: string[]) => (end.test(name) ? to.map((x) => name.replace(end, x)) : []);
  const out = [
    name,
    ...put(/у$/, 'а', ''), ...put(/ю$/, 'я', 'ь'), ...put(/е$/, 'а', '', 'я'), ...put(/ии$/, 'ия'), ...put(/и$/, 'ь', 'я', 'а'), ...put(/ы$/, 'а'), ...put(/ой$/, 'а'), ...put(/а$/, ''), ...put(/ом$/, ''),
    ...put(/(?:[дт][аеә]|[ғгқк][аеә]|[дтн][ыі]ң|[дтн][ыі]|[дтн][ае]н)$/, ''),
  ];
  return [...new Set(out)].filter((x) => x === name || x.length > 2).slice(0, 5);
}

/** Simple requests without a model. Names stay in the case they were written in: the search finds most of them. */
export function guess(text: string): Plan | null {
  const low = text.toLowerCase();
  const topic = topicOf(low);
  // What names a topic or an action is not a part of a name, also when it is two words.
  const rest = [...TOPIC_WORDS, ...ACTION_WORDS].reduce((s, [, r]) => s.replace(new RegExp(`\\S*(?:${r.source})\\S*`, 'gi'), ' '), text);
  const asked = ACTION_WORDS.find(([, r]) => r.test(low))?.[0];
  const several = asked === 'compare' || asked === 'route' || asked === 'tour';
  const parts = rest.split(several ? /[,;→]|\s(?:и|в|до|to|and|мен|және|with|с|-|—)\s/i : /[,;]/);
  const places = parts
    .map((p) =>
      p
        .replace(/[?!.«»"“”:]/g, ' ')
        .split(/\s+/)
        .filter((w) => w && !FILLER.test(w.toLowerCase()))
        .join(' '),
    )
    .filter((p) => p.length > 1)
    .slice(0, 6);
  const action: Action = asked && (asked === 'report' || places.length > 1) ? asked : topic ? 'show' : 'fly';
  return places.length || (action === 'show' && topic) || action === 'report' ? { do: action, places, topic } : null;
}

/** What a small model tells wrongly although it is well known. */
function certain(text: string, lang: Language): Plan | null {
  if (!/столиц|астаналар|capitals/i.test(text) || !/центральн\S* ази|средн\S* ази|орта\S* азия|central asia/i.test(text)) return null;
  const names: Record<Language, string[]> = { ru: ['Астана', 'Бишкек', 'Ташкент', 'Душанбе', 'Ашхабад'], kk: ['Астана', 'Бішкек', 'Ташкент', 'Душанбе', 'Ашхабад'], en: ['Astana', 'Bishkek', 'Tashkent', 'Dushanbe', 'Ashgabat'] };
  return { do: 'tour', places: names[lang], topic: null };
}

const isPlan = (v: unknown): v is Plan => !!v && typeof v === 'object' && Array.isArray((v as Plan).places) && typeof (v as Plan).do === 'string';

export async function understand(text: string, lang: Language, signal: AbortSignal): Promise<Understood> {
  const sure = certain(text, lang);
  if (sure) return { plan: sure, ms: null, down: false };
  try {
    const { plan, ms } = await api<{ plan: unknown; ms: number }>('/assistant/plan', { method: 'POST', body: { text: text.slice(0, 300) }, signal });
    if (!isPlan(plan)) return { plan: guess(text), ms: null, down: false };
    // A small model may miss a topic that stands there in plain words, and never the other way round.
    const simple = guess(text);
    if (simple?.do === 'report') return { plan: { ...plan, do: 'report', topic: null }, ms, down: false };
    const topic = plan.topic ?? topicOf(text);
    return { plan: { ...plan, topic, do: plan.do === 'fly' && topic ? 'show' : plan.do }, ms, down: false };
  } catch (e) {
    if (isAbort(e)) throw e;
    return { plan: guess(text), ms: null, down: true };
  }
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
