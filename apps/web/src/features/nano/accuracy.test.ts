import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import type { Language } from '@jafari/maps';
import { forms, type Plan, understand } from './plan';
import requests from './requests.json';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

/** A request as people write it and what it should lead to. */
interface Asked {
  lang: Language;
  text: string;
  do: Plan['do'] | 'none';
  /** Each place by any of its names. */
  places?: string[][];
  /** Places that the request does not name: so many are to come. */
  atLeast?: number;
  topic?: string[];
  /** Kept out of the work on the rules: only their number of failures is told. */
  held?: boolean;
}
const ALL = requests as Asked[];

/** What the plan does on the map; the same movement may be called by two words. */
const effect = (p: Plan) => (p.do === 'report' || p.do === 'route' || p.do === 'compare' ? p.do : p.places.length > 1 ? 'tour' : p.topic ? 'show' : 'fly');
const same = (a: string, b: string) => a.toLowerCase().replace(/ё/g, 'е') === b.toLowerCase().replace(/ё/g, 'е');

export function right(a: Asked, p: Plan | null): boolean {
  if (!p || a.do === 'none') return !p && a.do === 'none';
  if (effect(p) !== a.do) return false;
  if (a.do !== 'report' && !(a.topic ? a.topic.includes(p.topic ?? '') : !p.topic)) return false;
  if (a.atLeast) return p.places.length >= a.atLeast;
  return p.places.length === a.places!.length && a.places!.every((names, i) => forms(p.places[i]!).some((f) => names.some((n) => same(f, n))));
}

function tell(name: string, list: Asked[], plans: (Plan | null)[]) {
  const share = (held: boolean) => {
    const own = list.flatMap((a, i) => (!!a.held === held ? [right(a, plans[i]!)] : []));
    return { good: own.filter(Boolean).length, all: own.length };
  };
  const [open, held] = [share(false), share(true)];
  const wrong = list.flatMap((a, i) => (a.held || right(a, plans[i]!) ? [] : [`${a.text} → ${JSON.stringify(plans[i])}`]));
  if (process.env.NANO_TELL) writeFileSync(process.env.NANO_TELL, `${name}: ${open.good}/${open.all}, held back ${held.good}/${held.all}\n${wrong.join('\n')}\n`, { flag: 'a' });
  return { open: open.good / open.all, held: held.good / held.all };
}

it('the rules alone, when the model does not answer', async () => {
  vi.stubGlobal('fetch', async () => new Response('{}', { status: 503 }));
  const plans = [];
  for (const a of ALL) plans.push((await understand(a.text, a.lang, new AbortController().signal)).plan);
  vi.unstubAllGlobals();
  const r = tell('rules', ALL, plans);
  expect(Math.min(r.open, r.held)).toBeGreaterThan(0.75);
});

const { NANO_MAP: server, NANO_SAID: file } = process.env;
/**
 * NANO_MAP=http://127.0.0.1:9270 NANO_TELL=/tmp/tell.txt NANO_SAID=/tmp/said.json npx vitest run src/features/nano/accuracy.test.ts
 * What the model said is kept in NANO_SAID: work on the rules does not ask it again.
 */
describe.runIf(server)('with the model of a server', () => {
  it('understands', { timeout: 1_200_000 }, async () => {
    const real = fetch;
    const said: Record<string, { status: number; body: string; ms: number }> = file && existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
    vi.stubGlobal('fetch', async (path: string, o: RequestInit) => {
      const { text } = JSON.parse(String(o.body)) as { text: string };
      if (!said[text]) {
        const start = performance.now();
        const r = await real(new URL(path, server), o);
        const now = { status: r.status, body: await r.text(), ms: performance.now() - start };
        if (!r.ok) return new Response(now.body, { status: now.status });
        said[text] = now;
        if (file) writeFileSync(file, JSON.stringify(said));
      }
      return new Response(said[text]!.body, { status: said[text]!.status });
    });
    const plans: (Plan | null)[] = [];
    let down = 0;
    for (const a of ALL) {
      const u = await understand(a.text, a.lang, new AbortController().signal);
      plans.push(u.plan);
      if (u.down) down++;
    }
    const times = Object.values(said).map((x) => x.ms).sort((a, b) => a - b);
    const r = tell(`model and rules, asked ${times.length}, median ${times[times.length >> 1]?.toFixed(0)} ms, 90 % ${times[Math.floor(times.length * 0.9)]?.toFixed(0)} ms, no answer ${down}`, ALL, plans);
    expect(r.held).toBeGreaterThan(0);
  });
});
