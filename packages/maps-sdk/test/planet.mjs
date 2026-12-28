// Another body in a real browser: its poles, frames and heights. Needs a built SDK and a dataset with three frames:
//   JMAPS_MOON=…/datasets/moon/<version> node test/planet.mjs [webgl2|webgpu] [directory for screenshots]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { globSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const data = process.env.JMAPS_MOON;
if (!data) throw new Error('set JMAPS_MOON and run: cargo build --release -p mapengine --example map_serve');
const backend = process.argv[2] ?? 'webgl2';
const shots = process.argv[3];
if (shots) mkdirSync(shots, { recursive: true });
const port = Number(process.env.JMAPS_PORT ?? 9246);
const serve = process.env.JMAPS_SERVE ?? join(pkg, '../../target/release/examples/map_serve');
const server = spawn(serve, [join(data, 'tiles.jgf'), pkg, String(port), join(data, 'terrain.jgf')], { stdio: ['ignore', 'pipe', 'inherit'] });
process.on('exit', () => server.kill());
await new Promise((ok, fail) => (server.stdout.once('data', ok), server.once('exit', () => fail(new Error('the tile server stopped')))));
const executablePath = globSync(join(homedir(), '.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0];
const args = backend === 'webgpu'
  ? ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-webgpu-adapter=swiftshader', '--use-vulkan=swiftshader', '--use-angle=vulkan', '--ignore-gpu-blocklist']
  : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'];
const browser = await chromium.launch({ executablePath, args });
const errors = [];
const asked = new Set();
/** Deepest zoom of the heights: of the main file and of the polar ones. */
const depth = Number(process.env.JMAPS_DEPTH ?? 7);
const polar = Number(process.env.JMAPS_POLAR ?? depth);
/** The deepest heights that were asked for, by frame. */
const deepest = {};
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

try {
  const page = await browser.newPage({ viewport: { width: 900, height: 650 } });
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('request', (r) => {
    const m = /\/api\/v1\/(tiles|terrain)\/.*?(?:\?frame=(\w+))?$/.exec(r.url());
    if (!m) return;
    const frame = m[2] ?? 'main';
    asked.add(`${m[1]} ${frame}`);
    const z = /\/terrain\/[^/]+\/[^/]+\/(\d+)\//.exec(r.url());
    if (z) deepest[frame] = Math.max(deepest[frame] ?? 0, Number(z[1]));
  });
  const settle = () => page.waitForFunction(() => window.events.some((e) => e[0] === 'idle'), null, { timeout: 120_000 });
  const go = async (camera, name) => {
    await page.evaluate((c) => (window.events = [], window.map.jumpTo(c)), camera);
    await settle();
    if (shots) await page.screenshot({ path: join(shots, `${backend}-${name}.png`) });
  };
  await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&globe=1&relief=shading,surface&moon=${depth}&polar=${polar}&zoom=1&lng=20&lat=10`);
  await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
  assert.equal(await page.evaluate(() => window.failure), undefined);
  await settle();

  await check('the globe has its poles from the polar files', async () => {
    await go({ center: [0, 65], zoom: 2, pitch: 0, bearing: 0 }, 'globe');
    assert.ok(asked.has('tiles main') && asked.has('terrain north'), [...asked].join());
  });
  await check('places and the screen agree at the poles', async () => {
    for (const lat of [89.9, -89.9, 90]) {
      await go({ center: [30, lat], zoom: 6, bearing: 20, pitch: 45 }, `pole${lat}`);
      const off = await page.evaluate(() => {
        const p = window.map.project(window.map.unproject([300, 400]));
        return Math.hypot(p[0] - 300, p[1] - 400);
      });
      assert.ok(off < 0.5, `${lat}: ${off}`);
      const c = await page.evaluate(() => window.map.camera());
      assert.ok(Math.abs(c.center[1] - lat) < 0.01, JSON.stringify(c));
    }
    assert.ok(asked.has('terrain south') && asked.has('tiles south'), [...asked].join());
  });
  await check('heights are known in every frame', async () => {
    for (const center of [[-11.2, -43.3], [0, 88], [0, -88]]) {
      await go({ center, zoom: 7, pitch: 55, bearing: 0 }, `heights${center[1]}`);
      const h = await page.evaluate((c) => window.map.elevation(c), center);
      assert.ok(Number.isFinite(h) && Math.abs(h) < 12_000, `${center}: ${h}`);
      console.log(`     ${center}: ${Math.round(h)} m`);
    }
  });
  await check('every frame has heights of its own depth, contour lines too', async () => {
    await page.evaluate(() => window.map.setRelief({ contours: true }));
    // The rim of Shackleton, and a crater far from the poles.
    for (const [frame, center, want] of [['south', [129.8, -89.6], polar], ['main', [-11.2, -43.3], depth]]) {
      await go({ center, zoom: 10, pitch: 50, bearing: 0 }, `deep-${frame}`);
      assert.equal(deepest[frame], want, `${frame}: ${JSON.stringify(deepest)}`);
    }
    await page.evaluate(() => window.map.setRelief({ contours: false }));
  });
  await check('dragging goes over the pole', async () => {
    await go({ center: [0, 84], zoom: 3, pitch: 0, bearing: 0 }, 'before');
    const under = await page.evaluate(() => window.map.unproject([450, 200]));
    await page.mouse.move(450, 200);
    await page.mouse.down();
    await page.mouse.move(450, 480, { steps: 12 });
    await page.waitForTimeout(300);
    const now = await page.evaluate(() => [window.map.unproject([450, 480]), window.map.camera()]);
    await page.mouse.up();
    const angle = (a, b) => {
      const v = ([l, p]) => [Math.cos((p * Math.PI) / 180) * Math.cos((l * Math.PI) / 180), Math.cos((p * Math.PI) / 180) * Math.sin((l * Math.PI) / 180), Math.sin((p * Math.PI) / 180)];
      const [x, y] = [v(a), v(b)];
      return (Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]) * 180) / Math.PI;
    };
    assert.ok(angle(under, now[0]) < 1.5, `${under} ${now[0]}`);
    assert.ok(Math.abs(now[1].center[0]) > 90, `the other side: ${JSON.stringify(now[1])}`);
  });
  await check('names of points are on the map and lead to their points', async () => {
    // One place on the main frame, one in the circle of the pole that it does not have.
    for (const at of [[3.6, 26.1], [-90, 87]]) {
      await go({ center: [at[0], Math.min(at[1], 66)], zoom: 2.5, pitch: 0, bearing: 0 }, 'bare');
      await page.evaluate((at) => {
        window.events = [];
        window.map.setOverlay('sites', { type: 'points', coordinates: [at], labels: ['Hadley Apennine'], color: '#ffb000', outline: { color: '#fff', width: 2 } });
      }, at);
      await settle();
      if (shots) await page.screenshot({ path: join(shots, `${backend}-named${at[1]}.png`) });
      const hits = await page.evaluate((at) => {
        const p = window.map.project(at);
        // Beside the point: only its name is there.
        return [30, -30].flatMap((d) => window.map.queryOverlays([p[0] + d, p[1]], 0)).map((h) => [h.overlay, h.index]);
      }, at);
      assert.deepEqual(hits, [['sites', 0]]);
      await page.evaluate(() => window.map.setOverlay('sites', null));
    }
  });
  await check('pictures of the ground come from the frame of the map', async () => {
    const seen = await page.evaluate(async () => {
      const seen = new Set();
      window.events = [];
      const layer = { url: (f, z, x, y) => (seen.add(f), `/none/${f}/${z}/${x}/${y}`), frames: { main: { min_zoom: 0, max_zoom: 5 }, north: { min_zoom: 0, max_zoom: 5 } } };
      window.map.setPlanetLayer('p', layer);
      await new Promise((r) => setTimeout(r, 1500));
      window.map.setPlanetLayer('p', null);
      return [...seen];
    });
    assert.ok(seen.includes('north'), seen.join());
  });
  await check('the Sun, shadows, the Earth and stars', async () => {
    await page.evaluate(() => {
      window.map.setAtmosphere({ stars: true });
      window.map.setSunVector({ subsolar: [80, 1], time: new Date('2019-12-31T12:00:00Z') });
      window.map.setReliefShadows(true);
      window.map.setBodyInSky({ id: 'earth', subpoint: [1.4, 6.06], angularSize: 1.81, phase: 0.5, distance: 403_013_900 });
    });
    await go({ center: [-11.2, -20], zoom: 2, pitch: 0, bearing: 0 }, 'terminator');
    await go({ center: [20, -84], zoom: 11, pitch: 85, bearing: -18 }, 'earth');
    const c = await page.evaluate(() => window.map.camera());
    assert.ok(c.pitch > 84, JSON.stringify(c));
    await page.evaluate(() => (window.map.setSunVector(null), window.map.setBodyInSky(null), window.map.setReliefShadows(false)));
  });
  await check('a flight over the ground moves and can be stopped', async () => {
    const how = await page.evaluate(async () => {
      const from = window.map.camera().center;
      const path = Array.from({ length: 11 }, (_, i) => ({ position: [from[0], from[1] + i * 0.2], altitude: 12_000 }));
      const show = window.map.flight(path);
      await new Promise((r) => setTimeout(r, 4000));
      const moving = window.map.isMoving();
      show.stop();
      return [moving, await show.done];
    });
    assert.deepEqual(how, [true, 'stopped']);
  });
  const real = errors.filter((e) => !/404/.test(e));
  assert.deepEqual(real, []);
  const told = await page.evaluate(() => window.events.filter((e) => e[0] === 'error').map((e) => e[1]));
  assert.deepEqual(told, []);
} finally {
  await browser.close();
  server.kill();
}
process.exit(failed ? 1 : 0);
