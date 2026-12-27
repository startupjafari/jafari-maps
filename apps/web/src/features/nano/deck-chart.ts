import type { Language } from '@jafari/maps';
import { createElement } from 'react';
import { deckDict } from '../../i18n/nano-deck';
import { dayTime, num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { type Indicator, newest, type Territory } from '../../lib/statistics';
import { countryOf, landIn } from './answers';
import Chart, { type ChartData, SERIES } from './Chart';
import { countries, find, forecastAt, type Place } from './facts';
import { calculate, choose, say as valueText } from './own';
import { readQuery } from './own-ask';
import { own } from './own-store';
import { measures, nameOf, type Table } from './own-table';
import { seen } from './plan';
import type { Answer, Doing } from './turns';

const NB = '\u00A0';
const MOST_BARS = 15;
/** The tables of the world by the words for them; the longer meaning goes first. */
const INDICATORS: readonly [string, RegExp][] = [
  ['gdp_growth', /рост\S* (?:ввп|экономик)|(?:жіө|экономика)\S* өс|gdp growth|growth of (?:the )?(?:gdp|economy)/],
  ['gdp_ppp', /ппс|паритет|сатып алу қабілет|ppp|purchasing/],
  ['gdp_per_person', /ввп на|на душу|жан басына|gdp per|per capita/],
  ['gdp', /ввп|экономик|жіө|gdp|econom/],
  ['unemployment', /безработ|жұмыссыз|unemploy/],
  ['inflation', /инфляц|inflation/],
  ['internet', /интернет|internet/],
  ['co2', /co2|со2|co₂|carbon|углекисл|углерод|көмірқышқыл/],
  ['doctors', /врач|дәрігер|doctor/],
  ['beds', /коек|койк|кереует|төсек|hospital beds/],
  ['health_spend', /(?:расход|трат)\S* на (?:здрав|медиц)|денсаулық\S* шығын|health (?:spend|expend)/],
  ['infant_mortality', /младенч|детск\S* смерт|нәресте|infant|child mortality/],
  ['death_rate', /смертност|өлім|death|mortality/],
  ['life_expectancy', /продолжительност|өмір сүру|ұзақтығ|life expect/],
  ['fertility', /детей на|фертильн|бала саны|fertility|children per/],
  ['birth_rate', /рождаем|туу|birth/],
  ['urban', /городск\S* (?:насел|жител)|урбаниз|қала халқ|urban/],
  ['population_growth', /(?:рост|прирост)\S* населен|халық\S* өс|population growth/],
  ['density', /плотност|тығыз|density/],
  ['population', /населен|население|людей|жител|халқ|халық|адам|popul|people|inhabit/],
];
export const indicatorOf = (text: string) => INDICATORS.find(([, r]) => r.test(text.toLowerCase()))?.[0] ?? null;
const FIELDS: readonly ['temperature' | 'wind' | 'gusts' | 'precipitation' | 'humidity' | 'pressure', RegExp][] = [
  ['gusts', /порыв|екпін|gust/],
  ['wind', /вет(?:ер|р)|жел|wind/],
  ['precipitation', /осадк|дожд|снег|жауын|жаңбыр|қар(?![а-яё])|rain|snow|precip/],
  ['humidity', /влажн|ылғал|humid/],
  ['pressure', /давлен|қысым|pressure/],
  ['temperature', /температур|погод|тепл|холод|ауа рай|жылы|суық|weather|temperature|warm|cold/],
];

export const chartAnswer = (data: ChartData, a: Omit<Answer, 'view' | 'rows'>, more?: Answer['rows']): Answer => ({ ...a, ...(more && { rows: more }), view: () => createElement(Chart, { data }) });

/** A value as it is written everywhere: with its unit, short in the scale. */
export const amountOf = (i: Indicator, v: number, lang: Language) => {
  const unit = i.unit && i.unit !== 'people' ? unitName(i.unit, lang) : '';
  return `${num(lang, v, i.decimals)}${unit ? `${NB}${unit}` : ''}`;
};
/** In Kazakh millions are written as in Russian, thousands are not. */
const short = (lang: Language, v: number) => new Intl.NumberFormat(lang === 'kk' ? 'ru' : lang, { notation: Math.abs(v) >= 1e6 ? 'compact' : 'standard', maximumFractionDigits: 2 }).format(v);

/** All years of a number for up to three countries. */
export function yearsOf(i: Indicator, lands: readonly Territory[], lang: Language): ChartData | null {
  const lines = lands.slice(0, SERIES).flatMap((u) => {
    const points = i.years.flatMap((year, n) => {
      const v = u.values[i.id]?.[n];
      return v == null ? [] : [{ x: year, y: v, at: String(year), text: amountOf(i, v, lang) }];
    });
    return points.length > 1 ? [{ name: u.names[lang] ?? u.code, points }] : [];
  });
  return lines.length ? { is: 'lines', title: i.names[lang] ?? i.id, lines, tick: (y) => short(lang, y) } : null;
}

/** What the open table says of the question; `null`: it says nothing. */
export function chartOfTable(text: string, table: Table, spots: ReturnType<typeof own.get>['spots'], picked: ReadonlyMap<string, number>, lang: Language): { data: ChartData; whole: number } | null {
  const bare = text.replace(/(?:по(?:строй|кажи)\S*|нарисуй\S*|сделай\S*|draw|show|make|көрсет\S*|сыз\S*|жаса\S*)?\s*(?:столбчат\S* |линейн\S* |bar |line |pie )?(?:a |the )?(?:графи[кг]\S*|диаграмм\S*|гистограмм\S*|charts?|graphs?|plots?)(?: of| for)?/giu, ' ').replace(/\s+/g, ' ').trim();
  const read = readQuery(bare, table, picked);
  const q = read && 'query' in read ? read.query : null;
  const op = q?.operation;
  const base = table.cells.map((_, i) => i);
  // A question that names no column of the table is about something else.
  if (read && !q) return null;
  const column = op && 'column' in op && op.column !== null ? op.column : measures(table).find((c) => !table.columns[c]!.plain) ?? null;
  if (!q && bare && !/^(?:по |of |by )?(?:мо\S+ |эт\S+ |my |this |the |менің |осы )*(?:таблиц\S*|файл\S*|данны\S*|кесте\S*|file|table|data)?$/iu.test(bare)) return null;
  const { rows, said } = q ? choose({ ...q, near: null }, table, spots, base, null, lang) : { rows: base, said: '' };
  if (op?.do === 'group') {
    const by = table.columns[op.by]!;
    const groups = new Map<string, number[]>();
    for (const i of rows) {
      const v = by.kind === 'date' ? String(table.values[i]![op.by] ?? '') : String(table.cells[i]![op.by] ?? '').trim();
      if (v) groups.set(v, [...(groups.get(v) ?? []), i]);
    }
    const c = op.column === null ? null : table.columns[op.column]!;
    const list = [...groups].flatMap(([key, of]) => {
      const values = op.column === null ? [of.length] : of.map((i) => table.values[i]![op.column!]!).filter((v) => v !== null);
      if (!values.length) return [];
      const v = op.column === null ? of.length : calculate(op.how, values);
      return [{ key, name: by.kind === 'date' ? valueText(by, Number(key), lang) : key, value: v, text: c ? valueText(c, v, lang, op.how === 'avg' ? Math.max(1, c.digits) : c.digits) : num(lang, v) }];
    });
    const title = [c?.label ?? by.label, c && by.label, said].filter(Boolean).join(' · ');
    if (by.kind === 'date' && list.length > 2)
      return { data: { is: 'lines', title, lines: [{ name: title, points: list.sort((a, b) => +a.key - +b.key).map((x) => ({ x: +x.key, y: x.value, at: x.name, text: x.text })) }], tick: (y) => short(lang, y) }, whole: list.length };
    if (list.length < 2) return null;
    list.sort((a, b) => (b.value - a.value) * (op.low ? -1 : 1));
    return { data: { is: 'bars', title, bars: list.slice(0, op.n ?? MOST_BARS) }, whole: list.length };
  }
  if (column === null) return null;
  const c = table.columns[column]!;
  const low = op?.do === 'top' && op.low;
  const some = rows.filter((i) => table.values[i]![column] !== null).sort((a, b) => (table.values[b]![column]! - table.values[a]![column]!) * (low ? -1 : 1));
  if (some.length < 2) return null;
  const bars = some.slice(0, op?.do === 'top' ? Math.min(op.n, MOST_BARS) : MOST_BARS).map((i) => ({ name: nameOf(table, i), value: table.values[i]![column]!, text: valueText(c, table.values[i]![column]!, lang) }));
  return { data: { is: 'bars', title: [c.label, said].filter(Boolean).join(' · '), bars }, whole: some.length };
}

export async function chart(text: string, d: Doing): Promise<void> {
  const { lang } = d;
  const w = deckDict[lang].chart;
  const { table, spots, picked, name } = own.get();
  const mine = table && chartOfTable(text, table, spots, picked, lang);
  if (mine) {
    const shown = mine.data.is === 'bars' ? mine.data.bars.length : mine.whole;
    return d.answer(chartAnswer({ ...mine.data, title: '' }, { title: mine.data.title, text: shown < mine.whole ? w.others(shown) : '', note: name, own: true, how: { sources: [{ name }] } }));
  }
  const names = seen(text).map((x) => x.name);
  const id = indicatorOf(text);
  const s = id && (await countries());
  const i = s && s.indicators.find((x) => x.id === id);
  if (i) {
    const lands = (names.length ? names : d.last?.places.slice(0, 1).map((p) => p.name) ?? []).flatMap((n) => landIn(n, s.units) ?? []);
    const data = lands.length ? yearsOf(i, lands, lang) : null;
    if (!data || data.is !== 'lines') return d.answer({ title: w.none, text: names.length ? w.noneText : w.whatText });
    const [first] = data.lines;
    const [a, z] = [first!.points[0]!, first!.points.at(-1)!];
    if (data.lines.length === 1) {
      const place = await countryOf(first!.name, lang);
      if (place) await d.stage(place);
      if (d.signal.aborted) return;
    }
    const change = a.y > 0 && i.unit !== '%' ? `${z.y >= a.y ? '+' : '−'}${num(lang, Math.abs(z.y / a.y - 1) * 100)}${NB}%` : null;
    return d.answer(
      chartAnswer(data, {
        title: `${data.title}: ${data.lines.map((l) => l.name).join(', ')}`,
        text: data.lines.length > 1 ? `${w.years(a.x, z.x)}.` : [w.last(z.at, z.text), change && w.change(change)].filter(Boolean).join(' '),
        note: 'World Bank, CC BY 4.0',
        how: { sources: [{ name: 'World Bank', at: z.at }], method: i.about[lang] },
      }),
    );
  }
  const field = FIELDS.find(([, r]) => r.test(text.toLowerCase()))?.[0];
  if (field) {
    const place: Place | null = names[0] ? await find(names[0], lang, null, d.signal) : (d.last?.places[0] ?? null);
    const f = place && !place.wide && place.class !== 'country' ? await forecastAt(place.at, d.signal) : null;
    const unit = f?.fields.find((x) => x.id === field)?.unit ?? '';
    const from = Date.now() - 3_600_000;
    const points = (f?.times ?? []).filter((x) => x.at >= from && x.values[field]).map((x) => ({ x: x.at, y: x.values[field]!.value, at: dayTime(lang, x.at), text: `${num(lang, x.values[field]!.value, field === 'precipitation' ? 1 : 0)}${NB}${unitName(unit, lang)}` }));
    if (!place || points.length < 3) return d.answer({ title: place ? w.none : w.what, text: place ? w.noneText : w.whatText });
    await d.stage(place);
    if (d.signal.aborted) return;
    return d.answer(
      chartAnswer({ is: 'lines', title: `${w[field]}, ${unitName(unit, lang)}`, lines: [{ name: w[field], points }], tick: (y) => num(lang, y, Number.isInteger(y) ? 0 : 1) }, {
        title: `${w[field]}: ${place.name}`, text: w.forecast, note: `ECMWF${f!.issued ? ` · ${dayTime(lang, f!.issued)}` : ''}`, how: { sources: [{ name: 'ECMWF', ...(f!.issued && { at: f!.issued }) }] },
      }),
    );
  }
  d.answer({ title: w.what, text: w.whatText });
}

const THEN = ['population', 'urban', 'life_expectancy', 'infant_mortality', 'fertility', 'gdp', 'gdp_per_person', 'internet', 'co2'];
/** What the tables really have of two times: the first year and the last one. */
export async function thenNow(name: string, d: Doing): Promise<void> {
  const { lang } = d;
  const w = deckDict[lang].then;
  const s = await countries();
  const land = s && landIn(name, s.units);
  if (!land) return d.answer({ title: w.none, text: w.noneText(name) });
  const called = land.names[lang] ?? name;
  const rows = THEN.flatMap((id) => {
    const i = s.indicators.find((x) => x.id === id);
    const now = i && newest(land, i);
    const first = i?.years.findIndex((_, n) => land.values[id]?.[n] != null) ?? -1;
    if (!i || !now || first < 0 || i.years[first]! >= now.year - 4) return [];
    const was = land.values[id]![first]!;
    return [{ i, from: i.years[first]!, row: { name: i.names[lang] ?? id, value: w.row(amountOf(i, was, lang), i.years[first]!, amountOf(i, now.value, lang), now.year) } }];
  });
  if (!rows.length) return d.answer({ title: w.none, text: w.noneText(called) });
  const place = await countryOf(called, lang);
  if (place) await d.stage(place);
  if (d.signal.aborted) return;
  const data = yearsOf(rows[0]!.i, [land], lang);
  const a: Answer = {
    title: w.title(called), text: w.text(Math.min(...rows.map((r) => r.from))),
    rows: [...rows.map((r) => r.row), { name: w.quakes(called), value: '', ask: w.ask(called) }],
    note: 'World Bank, CC BY 4.0', how: { sources: [{ name: 'World Bank' }], limits: w.limits },
  };
  d.answer(data ? chartAnswer(data, a, a.rows) : a);
}
