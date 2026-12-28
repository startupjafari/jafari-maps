import type { Language } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { FileText } from 'lucide-react';
import { createElement } from 'react';
import { briefDict } from '../../i18n/nano-brief';
import { mineDict } from '../../i18n/nano-mine';
import { dayTime, num } from '../../i18n/plural';
import { type Brief, getBrief, keep, makeBrief, today } from './brief-data';
import BriefPlan from './BriefPlan';
import { type Outlook, type Rank, RULES, strength } from './judge';
import { placeOf, skyWords } from './mine';
import { firsts } from './mine-check';
import { HAZARDS } from './mine-events';
import { type Objects, ofTable, saved } from './mine-objects';
import type { Marked } from './MineOnMap';
import { eventWords, farOf } from './mine-words';
import { frameRows } from './own';
import { own } from './own-store';
import { nano, START } from './store';
import type { Answer, Doing } from './turns';
import { watch } from './watch-store';

const day = (lang: Language, iso: string) => new Date(`${iso}T12:00`).toLocaleDateString({ ru: 'ru-RU', kk: 'kk-KZ', en: 'en-GB' }[lang], { day: 'numeric', month: 'long' });
const ORDER: Record<Rank, number> = { danger: 0, watch: 1, calm: 2 };
const upper = (s: string) => s && s[0]!.toUpperCase() + s.slice(1);

/** One card for a brief of the server and for one made here. */
export function briefAnswer(b: Brief, lang: Language): Answer {
  const d = briefDict[lang];
  const m = mineDict[lang];
  const weather = (b.weather ?? []).map((c) => ({ rank: strength(c.outlook), name: d.allOf(c.name, c.n), n: c.n, at: c.at, value: skyWords(c.outlook, lang), outlook: c.outlook }));
  const near = b.events.flatMap((e) =>
    e.hits.map((h) => {
      const x = { at: h.event.position, value: h.event.value, level: h.event.level, km: h.km, name: '' };
      const rank: Rank = RULES[e.of].danger(x) ? 'danger' : RULES[e.of].watch(x) ? 'watch' : 'calm';
      return { rank, name: h.name, at: h.at, value: [e.of === 'quakes' || e.of === 'storms' ? eventWords(e.of, h.event, lang) : upper(m.one[e.of]), farOf(lang, h.km), h.n > 1 && (e.of === 'fires' ? m.points(h.n) : m.times(h.n))].filter(Boolean).join(' · '), of: e.of, event: h.event };
    }),
  );
  // The weather of the day first, then what is nearest.
  const said = [...weather.filter((w) => w.rank !== 'calm'), ...near.filter((x) => x.rank !== 'calm')].sort((p, q) => ORDER[p.rank] - ORDER[q.rank]);
  const count = (rank: Rank) => said.filter((x) => x.rank === rank).length;
  const calm = weather.filter((w) => w.rank === 'calm');
  const all: Outlook | null = calm.length ? { min: Math.min(...calm.map((w) => w.outlook.min)), max: Math.max(...calm.map((w) => w.outlook.max)), gusts: Math.max(...calm.map((w) => w.outlook.gusts)), rain: Math.max(...calm.map((w) => w.outlook.rain)), snow: 0, clouds: 0 } : null;
  const unknown = [...HAZARDS.filter((h) => !b.events.some((e) => e.of === h)).map((h) => m.names[h]), ...b.events.filter((e) => e.old).map((e) => d.old(m.names[e.of])), !b.weather && d.noForecast, b.weather && b.missing > 0 && d.missing(num(lang, b.missing)), b.skipped > 0 && d.skipped(num(lang, b.skipped))].filter(Boolean);
  const [danger, attention] = [count('danger'), count('watch')];
  const title = `${d.title(day(lang, b.day))} — ${danger || attention ? [danger > 0 && d.danger(danger), attention > 0 && d.watch(attention)].filter(Boolean).join(', ') : d.calm}`;
  const text = [d.checked(b.objects), unknown.length > 0 && d.unknown(unknown.join(', '))].filter(Boolean).join(' ');
  const around = b.events.filter((e) => e.objects || !e.old).map((e) => (e.objects ? d.near(upper(m.names[e.of]), farOf(lang, e.km), e.objects) : d.none(upper(m.names[e.of]), farOf(lang, e.km))));
  const calmRow = all && { name: d.weather, value: calm.length < weather.length ? d.weatherAll(skyWords(all, lang)) : skyWords(all, lang) };
  const note = `${(b.server ? d.fromServer : d.fromPage)(dayTime(lang, b.made))}${b.sources.length ? `. ${b.sources.join(', ')}` : ''}`;
  const more = [around.length > 0 && `${around.join('. ')}.`, d.rules, m.limits].filter(Boolean).join(' ');
  const marked: Marked = {
    objects: said.map((x) => ({ at: x.at, danger: x.rank === 'danger', own: false })),
    events: said.flatMap((x) => ('event' in x ? [{ of: x.of, event: x.event }] : [])), storms: [],
    links: said.flatMap((x) => ('event' in x ? [[x.at, x.event.position] as Marked['links'][number]] : [])),
  };
  const row = (x: { name: string; value: string; rank: Rank }) => `${x.rank === 'danger' ? m.danger : m.watch}: ${x.value}`;
  return {
    title, text, note, own: true,
    rows: [...said.slice(0, 100).map((x) => ({ name: x.name, value: row(x), place: placeOf({ name: x.name, at: x.at, rough: false }) })), ...(calmRow ? [calmRow] : [])],
    actions: [{
      label: m.pdf, icon: FileText,
      run: () => void paper(lang, {
        title, sub: d.checked(b.objects),
        blocks: [
          { text: [unknown.length > 0 && d.unknown(unknown.join(', '))].filter(Boolean).join(' ') },
          ...(said.length ? [{ heading: d.dangers, rows: said.slice(0, 1000).map((x) => ({ name: x.name, value: row(x), level: x.rank as 'danger' | 'watch' })) }] : []),
          // Everything that was looked at, also where nothing is wrong.
          ...(b.weather ? [{ heading: d.weather, rows: weather.slice(0, 1000).map((w) => ({ name: w.name, value: w.value, level: null })) }] : []),
          ...(around.length ? [{ heading: d.around, text: `${around.join('. ')}.` }] : []),
          { text: d.rules },
        ],
        sources: [note, '© OpenStreetMap'], limits: m.limits,
      }),
    }],
    view: () => createElement(BriefPlan, { marked, more }),
  };
}

async function paper(lang: Language, c: Omit<import('../report/paper').Paper, 'lang'>) {
  const m = mineDict[lang];
  const done = toast(m.making);
  try {
    await (await import('../report/paper')).savePaper({ lang, ...c });
    toast(m.made);
  } catch (e) {
    console.error('The brief was not saved:', e);
    toast(m.failed, { tone: 'error' });
  }
  done();
}

const seen = () => {
  keep({ day: today() });
  watch.set({ brief: null });
};
export async function carryBrief(d: Doing) {
  const { lang, signal } = d;
  const o: Objects = ofTable() ?? (await saved());
  if (signal.aborted) return;
  if (!o.list.length) return d.answer({ title: briefDict[lang].noObjects, text: briefDict[lang].noObjectsText });
  const b = await makeBrief(o, lang, signal);
  if (signal.aborted) return;
  seen();
  if (o.from === 'file') own.set({ shown: null });
  d.answer(briefAnswer(b, lang));
  frameRows(firsts(o));
}
/** One that the server has made. */
export async function openBrief(which: string, lang: Language) {
  const b = await getBrief(which);
  if (which === today()) seen();
  nano.set({ ...START, open: true, phase: 'done', text: briefDict[lang].title(day(lang, which)), answer: briefAnswer(b, lang) });
  const at = [...(b.weather ?? []).map((c) => c.at), ...b.events.flatMap((e) => e.hits.map((h) => h.at))];
  if (at.length) frameRows(at);
}
