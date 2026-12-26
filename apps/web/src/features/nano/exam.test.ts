import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';
import type { Language } from '@jafari/maps';
import { datasets } from '../../lib/data';
import { readTalk } from './dialogue';
import exam from './exam.json';
import { twoOf, wanted } from './meant';
import { forms, meet, type Plan, understand } from './plan';
import practice from './practice.json';
import { asQuestion, type Question, readQuestionText } from './questions';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

/**
 * What is to come of a request, any of `want`: "show:fires Сибирь", "compare:weather Осло;Берген|Bergen", "tour 3+", "weather:rain Осло".
 * The exam was written before the rules were worked on, and its mistakes were not looked at until the end: only their number was.
 */
interface Asked {
  lang: Language;
  text: string;
  want: string[];
}
const plain = (s: string) => s.toLowerCase().replace(/ё/g, 'е').normalize('NFD').replace(/(?<=[a-z])[\u0300-\u036f]/g, '').normalize('NFC');
const same = (a: string, b: string) => plain(a) === plain(b);

interface Came {
  is: string;
  of: string | null;
  places: string[];
}
const ofPlan = (p: Plan): Came => ({ is: p.do === 'report' || p.do === 'route' || p.do === 'compare' ? p.do : p.places.length > 1 ? 'tour' : p.topic ? 'show' : 'fly', of: p.topic, places: p.places });
function ofQuestion(q: Question): Came {
  const places = 'names' in q ? q.names : 'where' in q && q.where ? [q.where] : [];
  const of = q.is === 'weather' ? q.about : q.is === 'cities' || q.is === 'lands' ? q.by : q.is === 'count' ? q.topic : q.is === 'why' ? `${q.id}` : null;
  return { is: q.is, of, places };
}
export function fits(want: string, c: Came | null): boolean {
  if (!c) return want === 'none';
  const [, is, of, rest] = /^([a-z]+)(?::(\w+))?(?: (.*))?$/.exec(want)!;
  if (is !== c.is || (of && of !== c.of)) return false;
  // What was not asked for is not to be put on the map.
  if (!of && c.of && ['compare', 'tour'].includes(is!)) return false;
  const many = /^(\d)\+$/.exec(rest ?? '');
  if (many) return c.places.length >= Number(many[1]);
  if (rest === undefined) return ['cities', 'lands', 'quake', 'why', 'hello', 'thanks', 'help', 'none'].includes(is!) || !c.places.length;
  const names = rest ? rest.split(';') : [];
  return c.places.length === names.length && names.every((n, i) => forms(c.places[i]!).some((f) => n.split('|').some((x) => same(f, x))));
}

/** The way of `show()` without the map. */
async function come(a: Asked): Promise<{ came: Came | null; ms: number | null; asked: boolean }> {
  const whole = wanted(a.text);
  const text = twoOf(whole)?.first ?? whole;
  await meet(text, a.lang, new AbortController().signal);
  const talk = readTalk(text, null);
  if (talk) return { came: talk.do === 'plan' ? ofPlan(talk.plan) : { is: talk.do, of: null, places: [] }, ms: null, asked: false };
  const q = readQuestionText(text);
  if (q) return { came: ofQuestion(q), ms: null, asked: false };
  const u = await understand(text, a.lang, new AbortController().signal);
  const asked = u.ask && asQuestion(u.ask, u.plan?.places ?? [], text);
  if (asked) return { came: ofQuestion(asked), ms: u.ms, asked: true };
  return { came: u.plan && ofPlan(u.plan), ms: u.ms, asked: u.down !== null };
}

const { NANO_MAP: server, NANO_SAID: file, NANO_TELL: tell, NANO_SET: other, NANO_WRONG: wrong } = process.env;
const asked = (other ? JSON.parse(readFileSync(other, 'utf8')) : exam) as Asked[];

async function sit(name: string, list: readonly Asked[] = asked) {
  const got: (Asked & Awaited<ReturnType<typeof come>> & { good: boolean })[] = [];
  for (const a of list) {
    const r = await come(a);
    got.push({ ...a, ...r, good: a.want.some((w) => fits(w, r.came)) });
  }
  const share = (of: typeof got) => `${of.filter((x) => x.good).length}/${of.length} = ${((100 * of.filter((x) => x.good).length) / of.length).toFixed(1)} %`;
  const line = `${name}: ${share(got)}; ${(['ru', 'kk', 'en'] as const).map((l) => `${l} ${share(got.filter((x) => x.lang === l))}`).join('; ')}; to the model ${got.filter((x) => x.asked).length}`;
  if (tell) writeFileSync(tell, `${line}\n${wrong ? got.filter((x) => !x.good).map((x) => `  ${x.lang} ${x.text} → ${JSON.stringify(x.came)}${x.asked ? ' (model)' : ''} | ${x.want.join(' ~ ')}\n`).join('') : ''}`, { flag: 'a' });
  return got.filter((x) => x.good).length / got.length;
}

it('the rules alone', { timeout: 1_800_000 }, async () => {
  const real = fetch;
  vi.stubGlobal('fetch', async (path: string, o: RequestInit) => (server && path.includes('/search') ? real(new URL(path, server), o) : new Response('{}', { status: 503 })));
  if (server) datasets.set({ ...datasets.get(), current: { id: 'world' } as never });
  const r = await sit(server ? 'rules and the index' : 'rules');
  vi.unstubAllGlobals();
  if (!other) expect(r).toBeGreaterThan(0.6);
});

/** What the rules were made on: a change must not lose it. */
it.runIf(!other)('what has been learnt', { timeout: 60_000 }, async () => {
  vi.stubGlobal('fetch', async () => new Response('{}', { status: 503 }));
  const r = await sit('practice', practice as Asked[]);
  vi.unstubAllGlobals();
  expect(r).toBeGreaterThan(0.97);
});

/** NANO_MAP=http://127.0.0.1:9270 NANO_TELL=/tmp/tell.txt NANO_SAID=/tmp/said.json npx vitest run src/features/nano/exam.test.ts */
it.runIf(server)('the rules and the model', { timeout: 1_800_000 }, async () => {
  const real = fetch;
  const said: Record<string, { status: number; body: string; ms: number }> = file && existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
  const times: number[] = [];
  vi.stubGlobal('fetch', async (path: string, o: RequestInit) => {
    if (!path.includes('/assistant/plan')) return real(new URL(path, server), o);
    const key = (JSON.parse(String(o.body)) as { text: string }).text;
    if (!said[key]) {
      let [r, ms] = [new Response(null, { status: 503 }), 0];
      // It may be busy with somebody else: this measures how well it understands.
      for (let i = 0; i < 9 && r.status === 503; i++) {
        if (i) await new Promise((done) => setTimeout(done, 3000));
        const start = performance.now();
        r = await real(new URL(path, server), o);
        ms = performance.now() - start;
      }
      const body = await r.text();
      if (!r.ok) return new Response(body, { status: r.status });
      said[key] = { status: r.status, body, ms };
      if (file) writeFileSync(file, JSON.stringify(said));
    }
    times.push(said[key].ms);
    return new Response(said[key].body, { status: said[key].status });
  });
  await sit('rules and model');
  times.sort((a, b) => a - b);
  if (tell) writeFileSync(tell, `  asked ${times.length}, median ${times[times.length >> 1]?.toFixed(0)} ms, 90 % ${times[Math.floor(times.length * 0.9)]?.toFixed(0)} ms\n`, { flag: 'a' });
  vi.unstubAllGlobals();
});
