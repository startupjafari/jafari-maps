// The Earth and the Moon beside each other and the way between them, in a real browser. Needs a built SDK:
//   JMAPS_TILES=…/tiles.jgf JMAPS_MOON=…/datasets/moon/<version> node test/worlds.mjs [webgl2|webgpu] [directory for screenshots]
// JMAPS_PICTURES may name the sqlite file of `scripts/worlds.mjs earth`: then the Earth has its picture.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { globSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const { JMAPS_TILES: earth, JMAPS_MOON: moon, JMAPS_PICTURES: pictures } = process.env;
if (!earth || !moon) throw new Error('set JMAPS_TILES and JMAPS_MOON and run: cargo build --release -p mapengine --example map_serve');
const backend = process.argv[2] ?? 'webgl2';
const shots = process.argv[3];
if (shots) mkdirSync(shots, { recursive: true });
const port = Number(process.env.JMAPS_PORT ?? 9248);
const serve = process.env.JMAPS_SERVE ?? join(pkg, '../../target/release/examples/map_serve');
const servers = [[earth, port], [join(moon, 'tiles.jgf'), port + 1, join(moon, 'terrain.jgf')]].map(([tiles, at, heights]) =>
  spawn(serve, [tiles, pkg, String(at), ...(heights ? [heights] : [])], { stdio: ['ignore', 'pipe', 'inherit'] }));
process.on('exit', () => servers.forEach((s) => s.kill()));
await Promise.all(servers.map((s) => new Promise((ok, fail) => (s.stdout.once('data', ok), s.once('exit', () => fail(new Error('a tile server stopped')))))));
const executablePath = globSync(join(homedir(), '.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0];
const args = backend === 'webgpu'
  ? ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-webgpu-adapter=swiftshader', '--use-vulkan=swiftshader', '--use-angle=vulkan', '--ignore-gpu-blocklist']
  : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'];
const browser = await chromium.launch({ executablePath, args });
const marble = pictures && new DatabaseSync(pictures, { readOnly: true }).prepare('SELECT data FROM tiles WHERE z = ? AND x = ? AND y = ?');
let failed = false;

async function check(name, f) {
  const t = performance.now();
  try {
    await f();
    console.log(`ok   ${name} (${Math.round(performance.now() - t)} ms)`);
  } catch (e) {
    failed = true;
    console.log(`FAIL ${name}\n${e.stack}`);
  }
}

/** `hold`: nothing of the Moon comes before `release`. */
async function open(query = '', { size = [1000, 650], reduced = false, touch = false } = {}) {
  const page = await browser.newPage({ viewport: { width: size[0], height: size[1] }, reducedMotion: reduced ? 'reduce' : 'no-preference', hasTouch: touch });
  page.errors = [];
  page.on('pageerror', (e) => page.errors.push(String(e)));
  page.on('console', (m) => m.type() === 'error' && page.errors.push(m.text()));
  page.waiting = new Set();
  page.on('request', (r) => page.waiting.add(r));
  for (const e of ['requestfinished', 'requestfailed']) page.on(e, (r) => page.waiting.delete(r));
  page.outside = [];
  page.on('request', (r) => new URL(r.url()).hostname === '127.0.0.1' || r.url().startsWith('blob:') || page.outside.push(r.url()));
  let gate = Promise.resolve();
  page.hold = () => {
    let free;
    gate = new Promise((r) => (free = r));
    return free;
  };
  await page.route(/\/api\/v1\/\w+\/moon\//, async (r) => {
    await gate;
    const u = new URL(r.request().url());
    u.port = String(port + 1);
    await r.fulfill({ response: await r.fetch({ url: u.href }) }).catch(() => {});
  });
  await page.route('**/pictures/**', (r) => {
    const [z, x, y] = new URL(r.request().url()).pathname.split('/').slice(-3).map(Number);
    const t = marble?.get(z, x, y);
    return r.fulfill(t ? { body: Buffer.from(t.data), contentType: 'image/jpeg' } : { status: 404 });
  });
  await page.goto(`http://127.0.0.1:${port}/test/worlds.html?backend=${backend}&depth=${process.env.JMAPS_DEPTH ?? 7}&polar=${process.env.JMAPS_POLAR ?? 7}${pictures ? '&pictures' : ''}${query}`);
  await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
  assert.equal(await page.evaluate(() => window.failure), undefined);
  return page;
}
const seen = (page) => page.waitForFunction(() => window.map.neighbour(), null, { timeout: 60_000 });
/** Nothing is on its way and nothing is drawn any more. */
async function rest(page) {
  const until = Date.now() + 60_000;
  for (let still = 0, last = -1; still < 3; ) {
    if (Date.now() > until) throw new Error('the map never rests');
    await page.waitForTimeout(350);
    const drawn = await page.evaluate(() => window.map.stats().drawn);
    still = drawn === last && page.waiting.size === 0 ? still + 1 : 0;
    last = drawn;
  }
}
const arrived = (page) => page.waitForFunction(() => window.arrived, null, { timeout: 90_000 }).then(() => page.evaluate(() => window.arrived));
const shot = (page, name) => shots && page.screenshot({ path: join(shots, `${backend}-${name}.png`) });
const spot = (page) => page.evaluate(() => window.map.neighbour());

try {
  await check('each world shows the other one, and nothing is drawn at rest', async () => {
    for (const [world, other] of [['earth', 'moon'], ['moon', 'earth']]) {
      const page = await open(`&world=${world}`);
      await seen(page);
      await rest(page);
      const s = await spot(page);
      assert.equal(s.id, other);
      assert.equal(s.toScale, false);
      assert.ok(s.x + s.radius < 1000 && s.y - s.radius > 0, JSON.stringify(s));
      const before = await page.evaluate(() => window.map.stats().drawn);
      await page.waitForTimeout(1000);
      assert.equal(await page.evaluate(() => window.map.stats().drawn), before);
      await shot(page, `beside-${world}`);
      assert.deepEqual([page.errors, page.outside], [[], []]);
      await page.close();
    }
  });

  await check('panels, zoom and a wrong neighbour', async () => {
    const page = await open();
    await seen(page);
    await page.evaluate(() => window.map.setNeighbour({ id: 'moon', padding: { right: 320, top: 60 } }));
    await rest(page);
    const s = await spot(page);
    assert.ok(s.x + s.radius <= 680 || s.x < 500, JSON.stringify(s));
    await page.evaluate(() => (window.map.setNeighbour({ id: 'moon' }), window.map.jumpTo({ zoom: 6 })));
    await rest(page);
    assert.equal(await spot(page), null);
    await page.evaluate(() => window.map.jumpTo({ zoom: 1.8 }));
    await seen(page);
    const wrong = await page.evaluate(() => {
      const fails = (f) => { try { f(); return false; } catch (e) { return e instanceof TypeError; } };
      return [{ id: 'earth' }, { id: 'mars' }, { id: 'moon', time: NaN }].map((n) => fails(() => window.map.setNeighbour(n)));
    });
    assert.deepEqual(wrong, [true, true, true]);
    await page.evaluate(() => window.map.setNeighbour(null));
    await page.waitForFunction(() => !window.map.neighbour());
    await page.close();
  });

  await check('a pointer finds it, a finger beside it as well', async () => {
    const page = await open();
    await seen(page);
    await rest(page);
    const s = await spot(page);
    await page.mouse.move(s.x, s.y);
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'bodyhover' && e[1] === 'moon'));
    await page.mouse.click(s.x, s.y);
    await page.mouse.move(500, 325);
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'bodyhover' && e[1] === null));
    await page.mouse.click(500, 325);
    const clicks = await page.evaluate(() => window.events.filter((e) => e[0] === 'click').map((e) => e[1].body ?? null));
    assert.deepEqual(clicks, ['moon', null]);
    await page.close();
    const phone = await open('', { size: [360, 640], touch: true });
    await seen(phone);
    await rest(phone);
    const t = await spot(phone);
    await phone.touchscreen.tap(t.x, t.y - t.radius - 6);
    await phone.waitForFunction(() => window.events.some((e) => e[0] === 'click' && e[1].body === 'moon'));
    await shot(phone, 'phone');
    await phone.close();
  });

  await check('there and back in one movement, without an empty picture', async () => {
    const page = await open('', { size: [560, 400] });
    await seen(page);
    await rest(page);
    // Frames come one by one when they are asked for: a slow machine sees as many moments of the way as a fast one.
    await page.evaluate(() => {
      const real = window.requestAnimationFrame.bind(window);
      let queue = null;
      window.requestAnimationFrame = (f) => (queue ? queue.push(f) : real(f));
      window.hold = () => (queue = []);
      window.free = () => {
        const left = queue;
        queue = null;
        left.forEach((f) => real(f));
      };
      window.pump = () => new Promise((done) => real((t) => {
        for (const f of queue.splice(0)) f(t);
        done();
      }));
    });
    for (const [to, name] of [['moon', 'there'], ['earth', 'home']]) {
      await page.evaluate((to) => (window.hold(), window.go(to)), to);
      const list = [];
      for (let i = 0; !(await page.evaluate(() => window.arrived)); i++) {
        await page.evaluate(async () => {
          for (let n = 0; n < 2; n++) {
            await window.pump();
            await new Promise((r) => setTimeout(r, 50));
          }
        });
        // Is there anything besides the sky?
        const png = await page.screenshot(shots ? { path: join(shots, `${backend}-${name}-${String(i).padStart(3, '0')}.png`) } : {});
        // A plain picture of this size is packed into a few KB.
        list.push(png.length);
        assert.ok(i < 400, 'it never arrives');
      }
      await page.evaluate(() => window.free());
      assert.equal(await arrived(page), to);
      assert.ok(list.length > 20 && Math.min(...list) > 12_000, list.join());
      await seen(page);
      await rest(page);
      assert.equal(await page.evaluate(() => document.querySelectorAll('canvas').length), 1);
      assert.equal(await page.evaluate(() => document.querySelector('[inert]')), null);
      assert.equal((await spot(page)).id, to === 'moon' ? 'earth' : 'moon');
    }
    // The page may go on cleaning up what it had on the old map.
    await page.evaluate(() => {
      const off = window.old.on('move', () => {});
      off();
      window.old.setNeighbour(null);
      window.old.setOverlay('any', null);
      window.old.setBodyInSky(null);
      window.old.destroy();
      window.way.back();
    });
    assert.deepEqual([page.errors, page.outside], [[], []]);
    await page.close();
  });

  await check('the way can be left, by Escape as well, and nothing has changed', async () => {
    const page = await open();
    await seen(page);
    await rest(page);
    const stand = () => page.evaluate(() => JSON.stringify([window.map.camera(), window.map.neighbour()], (_, v) => (typeof v === 'number' ? Math.round(v * 1e6) / 1e6 : v)));
    const before = await stand();
    for (const by of ['back', 'Escape']) {
      const free = page.hold();
      await page.evaluate(() => (window.events.length = 0, window.go('moon')));
      await page.waitForTimeout(1500);
      assert.equal(await page.evaluate(() => { try { window.go('moon'); return ''; } catch (e) { return e.message; } }), 'The map is on its way to another world already');
      if (by === 'back') await page.evaluate(() => (window.way.back(), window.way.back()));
      else await page.keyboard.press('Escape');
      assert.equal(await arrived(page), 'back');
      free();
      await rest(page);
      assert.equal(await stand(), before);
      assert.deepEqual(await page.evaluate(() => window.events.filter((e) => e[0] === 'move')), []);
    }
    await page.close();
  });

  await check('the ball waits for a world that is late, without frames', async () => {
    const page = await open();
    await seen(page);
    const free = page.hold();
    await page.evaluate(() => window.go('moon'));
    await page.waitForFunction(() => {
      const d = window.map.stats().drawn;
      const same = d === window.drawn && window.map.camera().zoom < 0.5;
      window.drawn = d;
      return same;
    }, null, { timeout: 60_000, polling: 900 });
    assert.equal(await page.evaluate(() => window.arrived), undefined);
    await shot(page, 'waiting');
    free();
    assert.equal(await arrived(page), 'moon');
    await page.close();
  });

  await check('from the ground to the ground', async () => {
    const page = await open();
    await page.evaluate(() => window.map.jumpTo({ center: [76.9, 43.2], zoom: 10, pitch: 40 }));
    await rest(page);
    await page.evaluate(() => window.go('moon', { center: [-11.2, -43.3], zoom: 6, pitch: 50 }));
    assert.equal(await arrived(page), 'moon');
    await page.waitForFunction(() => { const c = window.map.camera(); return Math.abs(c.zoom - 6) < 0.01 && Math.abs(c.pitch - 50) < 0.1; }, null, { timeout: 60_000 });
    assert.deepEqual(page.errors, []);
    await page.close();
  });

  await check('with less motion one map dissolves into the other', async () => {
    const page = await open('', { reduced: true });
    await seen(page);
    await page.evaluate(() => window.go('moon', { zoom: 5, pitch: 30 }));
    // The camera of the first map stands.
    const c = await page.evaluate(() => new Promise((r) => setTimeout(() => r(window.arrived ? null : window.map.camera().zoom), 150)));
    assert.ok(c === null || Math.abs(c - 1.8) < 1e-6, String(c));
    assert.equal(await arrived(page), 'moon');
    assert.ok(Math.abs((await page.evaluate(() => window.map.camera().zoom)) - 5) < 1e-6);
    await page.close();
  });

  await check('a world that cannot be shown is told, and the map is back', async () => {
    const page = await open();
    await seen(page);
    await page.evaluate(() => {
      const way = window.map.travelTo({ dataset: { id: 'moon', version: 'dev', bbox: [-180, -90, 180, 90], min_zoom: 0, max_zoom: 5, body: { id: 'moon', radius: 1737400 } }, camera: { center: [0, 0], zoom: 2, bearing: 0, pitch: 0 }, prepare() { throw new Error('no luck'); } });
      way.done.catch((e) => (window.arrived = e.message));
    });
    assert.equal(await arrived(page), 'no luck');
    await seen(page);
    assert.equal(await page.evaluate(() => document.querySelectorAll('canvas').length), 1);
    await page.close();
  });
} finally {
  await browser.close();
}
process.exit(failed ? 1 : 0);
