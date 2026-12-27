import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';
import { datasets } from '../../lib/data';
import { readTalk } from './dialogue';
import { type Came, fits, ofPlan, ofQuestion } from './judge-many';
import held from './many-held.json';
import { type Level, many, type Many } from './many';
import { twoOf, wanted } from './meant';
import { meet, understand } from './plan';
import { asQuestion, readQuestionText } from './questions';
import { READERS } from './show';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const { NANO_MAP: server, NANO_SAID: file, NANO_TELL: tell, NANO_PART: part } = process.env;
const LEVELS: readonly Level[] = ['easy', 'middle', 'hard'];

/** The way of `show()` from the words to what will be done, without the map. */
async function come(a: Pick<Many, 'text' | 'lang'>): Promise<{ came: Came | null; next: string | null; asked: boolean; ms: number | null }> {
  const reader = READERS.find((r) => r(a.text, a.lang, null));
  if (reader) return { came: { is: `read:${reader.name.slice(4).toLowerCase()}`, of: null, places: [] }, next: null, asked: false, ms: null };
  const whole = wanted(a.text);
  const two = twoOf(whole);
  const text = two?.first ?? whole;
  const next = two?.next ?? null;
  const { signal } = new AbortController();
  await meet(text, a.lang, signal);
  const talk = readTalk(text, null);
  if (talk) return { came: talk.do === 'plan' ? ofPlan(talk.plan) : { is: talk.do, of: null, places: [] }, next, asked: false, ms: null };
  const q = readQuestionText(text);
  if (q) return { came: ofQuestion(q), next, asked: false, ms: null };
  const u = await understand(text, a.lang, signal);
  const asked = u.ask && asQuestion(u.ask, u.plan?.places ?? [], text);
  return { came: asked ? ofQuestion(asked) : u.plan && ofPlan(u.plan), next, asked: u.down !== null, ms: u.ms };
}

/** NANO_MAP=http://127.0.0.1:9270 NANO_TELL=/tmp/many.json NANO_SAID=/tmp/said.json NANO_PART=0/4 npx vitest run src/features/nano/many.test.ts */
it('three thousand requests', { timeout: 3_600_000 }, async () => {
  const list = many();
  for (const l of LEVELS) expect(list.filter((x) => x.level === l)).toHaveLength(1000);
  const said: Record<string, { status: number; body: string; ms: number }> = file && existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
  const real = fetch;
  vi.stubGlobal('fetch', async (path: string, o: RequestInit) => {
    if (!server) return new Response('{}', { status: 503 });
    if (!path.includes('/assistant/plan')) return real(new URL(path, server), o);
    if (!file) return new Response('{}', { status: 503 });
    const key = (JSON.parse(String(o.body)) as { text: string }).text;
    if (!said[key]) {
      let [r, ms] = [new Response(null, { status: 503 }), 0];
      for (let i = 0; i < 20 && r.status === 503; i++) {
        if (i) await new Promise((done) => setTimeout(done, 1500));
        const start = performance.now();
        r = await real(new URL(path, server), o);
        ms = performance.now() - start;
      }
      const body = await r.text();
      if (!r.ok) return new Response(body, { status: r.status });
      said[key] = { status: r.status, body, ms };
      writeFileSync(file, JSON.stringify(said));
    }
    return new Response(said[key].body, { status: said[key].status });
  });
  if (server) datasets.set({ ...datasets.get(), current: { id: 'world' } as never });
  const [mine, of] = part?.split('/').map(Number) ?? [0, 1];
  const got: (Many & Awaited<ReturnType<typeof come>> & { good: boolean })[] = [];
  for (const [i, a] of list.entries()) {
    if (i % of! !== mine) continue;
    const r = await come(a);
    got.push({ ...a, ...r, good: a.want.some((w) => fits(w, r.came)) && (!a.offers || !!r.next || r.came?.is === 'read:self') });
  }
  vi.unstubAllGlobals();
  if (tell) writeFileSync(tell, JSON.stringify(got));
  // Rules alone, without the index of the map and the model.
  for (const l of LEVELS) {
    const own = got.filter((x) => x.level === l);
    expect(own.filter((x) => x.good).length / own.length, l).toBeGreaterThan({ easy: 0.99, middle: 0.98, hard: 0.97 }[l]);
  }
});

/** Other words for the kinds that went wrong, written before the rules were mended and never worked on. NANO_HELD=file keeps what came. */
it('requests that the rules have not seen', { timeout: 60_000 }, async () => {
  vi.stubGlobal('fetch', async () => new Response('{}', { status: 503 }));
  const got = [];
  for (const a of held as { lang: Many['lang']; said: string; want: string[] }[]) {
    const r = await come({ text: a.said, lang: a.lang });
    got.push({ ...a, ...r, good: a.want.some((w) => fits(w, r.came)) });
  }
  vi.unstubAllGlobals();
  if (process.env.NANO_HELD) writeFileSync(process.env.NANO_HELD, JSON.stringify(got));
  expect(got.filter((x) => x.good).length / got.length).toBeGreaterThan(0.8);
});
