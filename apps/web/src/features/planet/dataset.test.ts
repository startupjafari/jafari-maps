import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { getEphemeris, getMissions, say } from './api';
import { craftAt, placeAt, since, until } from './ephemeris';
import { distance, skyAt } from './geo';

/* The files of an installed dataset through the readers of the web: `MOON_DATASET=<folder of a version>`. Nothing is said of how many
 * landings there are: the lists change with their sources. */
const dir = process.env.MOON_DATASET;
/** Answers of JPL Horizons, in the repository beside the program that builds the tables. */
const views = process.env.MOON_VIEWS ?? join(process.cwd(), '../../crates/planet/data/horizons/views.tsv');
const RADIUS = 1_737_400;
const file = (name: string) => JSON.parse(readFileSync(join(dir!, name), 'utf8')) as Record<string, never>;
const serve = (name: string) => vi.stubGlobal('fetch', async () => new Response(JSON.stringify(file(name)), { headers: { 'content-type': 'application/json' } }));
const good = ([lon, lat]: readonly number[]) => Math.abs(lon!) <= 180 && Math.abs(lat!) <= 90;

describe.skipIf(!dir || !existsSync(join(dir, 'missions.json')))('a real dataset', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('keeps every landing and track, with its words, its place and its source', async () => {
    serve('missions.json');
    const raw = file('missions.json') as unknown as { sites: unknown[]; tracks: { lines: unknown[] }[]; missing_tracks: unknown[] };
    const m = await getMissions('moon');
    expect([m.landings.length, m.tracks.length, m.untracked.length]).toEqual([raw.sites.length, raw.tracks.length, raw.missing_tracks.length]);
    for (const l of m.landings) {
      for (const w of [l.names, l.kind, l.outcome]) for (const lang of ['kk', 'ru', 'en'] as const) expect(say(w, lang), l.id).not.toBe('');
      expect(good(l.position) && l.date !== null, l.id).toBe(true);
      for (const s of [l.source, ...l.facts]) expect(s?.product && s.url && s.license, `${l.id} ${s?.id}`).toBeTruthy();
      expect(l.confidence, l.id).not.toBeNull();
    }
    for (const t of m.tracks) {
      const long = t.lines.reduce((n, l) => n + l.slice(1).reduce((s, p, i) => s + distance(l[i]!, p, RADIUS), 0), 0);
      expect(t.source?.product && say(t.kind, 'ru') && say(t.method, 'kk'), t.id).toBeTruthy();
      expect(Math.abs(long - t.drawn_m!) / t.drawn_m!, t.id).toBeLessThan(0.02);
      expect(m.landings.some((l) => l.id === t.mission), t.id).toBe(true);
    }
  });

  it.skipIf(!existsSync(views))('puts the Sun and the Earth where Horizons does', async () => {
    serve('ephemeris.json');
    const e = await getEphemeris('moon');
    const rows = readFileSync(views, 'utf8').split('\n').filter((l) => l && !l.startsWith('#'));
    let seen = 0;
    for (const row of rows) {
      const c = row.split('\t');
      const [lon, lat, , unix, az, height] = c.slice(1, 7).map(Number) as number[];
      const p = placeAt(c[0] === 'sun' ? e.sun! : e.earth!, unix! * 1000);
      if (!p) continue;
      const s = skyAt([lon!, lat!], p.position, (p.km! * 1000) / RADIUS);
      expect(Math.abs(s.elevation - height!), row).toBeLessThan(0.05);
      // Near the zenith a direction turns by much for nothing.
      if (Math.abs(height!) < 80) expect(Math.abs(((s.azimuth - az! + 540) % 360) - 180), row).toBeLessThan(0.1);
      seen++;
    }
    expect(seen).toBeGreaterThan(10);
    expect(placeAt(e.sun!, Date.UTC(2060, 0, 1))).toBeNull();
  });

  it('flies the spacecraft only within their tables', async () => {
    serve('ephemeris.json');
    const { orbits } = await getEphemeris('moon');
    // One without its columns would silently be missing from the list.
    expect(orbits.map((o) => o.id)).toEqual((file('ephemeris.json') as unknown as { orbits: { id: string }[] }).orbits.map((o) => o.id));
    for (const o of orbits) {
      const [a, b] = [since(o.way), until(o.way)];
      for (let i = 0; i <= 50; i++) {
        const p = craftAt(o.way, a + ((b - a) * i) / 50, RADIUS);
        expect(p && good(p.position) && p.km > 0, o.id).toBe(true);
      }
      expect(craftAt(o.way, b + o.way.step, RADIUS)).toBeNull();
      expect(o.source?.product, o.id).toBeTruthy();
    }
  });
});
