// Wind, flows, cells and heat in a real browser; like browser.mjs:
//   JMAPS_TILES=…/tiles.jgf node test/effects.mjs [webgl2|webgpu] [directory for screenshots]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { globSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const repo = resolve(pkg, '../..');
const backend = process.argv[2] ?? 'webgl2';
const shots = process.argv[3];
const tiles = process.env.JMAPS_TILES ?? globSync(join(repo, '.deploy/data/datasets/kazakhstan/*/tiles.jgf'))[0];
const port = Number(process.env.JMAPS_PORT ?? 9246);
const server = spawn(join(repo, 'target/release/examples/map_serve'), [tiles, pkg, String(port)], { stdio: ['ignore', 'pipe', 'inherit'] });
process.on('exit', () => server.kill());
await new Promise((ok, fail) => (server.stdout.once('data', ok), server.once('exit', () => fail(new Error('the tile server stopped')))));
const executablePath = globSync(join(homedir(), '.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0];
const args = backend === 'webgpu'
  ? ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-webgpu-adapter=swiftshader', '--use-vulkan=swiftshader', '--use-angle=vulkan', '--ignore-gpu-blocklist']
  : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'];
const browser = await chromium.launch({ executablePath, args });
if (shots) mkdirSync(shots, { recursive: true });

const page = await browser.newPage({ viewport: { width: 900, height: 600 } });
const errors = [];
page.on('pageerror', (e) => errors.push(String(e)));
page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
await page.addInitScript(() => {
  const make = globalThis.GPUAdapter?.prototype.requestDevice;
  if (make) GPUAdapter.prototype.requestDevice = async function (...a) { return (window.device = await make.apply(this, a)); };
});
let failed = false;
async function check(name, f) {
  try {
    await f();
    console.log(`ok   ${name}`);
  } catch (e) {
    failed = true;
    console.log(`FAIL ${name}\n${e.stack}`);
  }
}
const idle = () => page.waitForFunction(() => window.events.some((e) => e[0] === 'idle'), null, { timeout: 60_000 });
const after = async (f, ...a) => {
  // In one go: an `idle` of what was before must not come in between.
  const v = await page.evaluate(`window.events = []; (${f})(${a.map((x) => JSON.stringify(x)).join()})`);
  await idle();
  return v;
};
const shot = async (name) => shots && page.screenshot({ path: join(shots, `${backend}-${name}.png`) });
const stats = () => page.evaluate(() => map.stats());

/** All four at once, each with an opacity. */
const set = () => {
  const east = new Float32Array(200).fill(9);
  map.setWind({ bounds: [-180, -90, 180, 90], columns: 20, rows: 10, east, north: new Float32Array(200).fill(4) });
  const cells = ['8420e61ffffffff', '8420e63ffffffff'];
  map.setOverlay('cells', { type: 'hexes', color: '#fff', cells, colors: ['#1b64be', '#84b9f3'], heights: [90000, 30000] });
  map.setOverlay('ways', { type: 'flows', color: '#4cc3ff', coordinates: [[[68, 45], [80, 45]]], widths: [6] });
  map.setOverlay('warm', { type: 'heat', coordinates: [[70, 48], [70.5, 48]], ramp: ['#15457c', '#d6ecff'] });
  map.setOverlayOpacity('cells', 0.9);
};

try {
  await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&lng=74&lat=45&zoom=5`);
  await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
  assert.equal(await page.evaluate(() => window.failure), undefined);
  await idle();
  const empty = (await stats()).gpuMemory;

  await check('all four are drawn and found, and the map is idle', async () => {
    await after(set);
    assert.ok((await stats()).gpuMemory > empty);
    const at = await page.evaluate(() => [[74, 45], [76.9, 43.5], [70, 48]].map((p) => map.queryOverlays(map.project(p)).map((h) => [h.overlay, h.type, h.index])));
    assert.deepEqual(at[0], [['ways', 'flow', 0]]);
    assert.deepEqual(at[1].map((h) => h.slice(0, 2)), [['cells', 'hex']]);
    assert.deepEqual(at[2], [], 'heat has no parts');
    await shot('all');
    // The middles of cells instead of points: the same picture.
    await after(() => map.setOverlay('warm', { type: 'heat', cells: ['8420e61ffffffff'], ramp: ['#15457c', '#d6ecff'] }));
    await after(set);
  });
  await check('the pointer shows what can be chosen', async () => {
    const p = await page.evaluate(() => map.project([74, 45]));
    await page.mouse.move(p[0], p[1]);
    await page.waitForFunction(() => document.getElementById('map').firstElementChild.style.cursor === 'pointer' || document.querySelector('canvas').parentElement.style.cursor === 'pointer');
  });
  await check('columns on a tilted map and on the globe', async () => {
    await after(() => map.jumpTo({ pitch: 55 }));
    await shot('tilted');
    await after(() => (map.jumpTo({ pitch: 0, zoom: 3 }), map.setProjection('globe')));
    await shot('globe');
    await after(() => (map.setProjection('mercator'), map.jumpTo({ zoom: 5 })));
  });
  await check('with performance and with less motion everything stands', async () => {
    for (const [on, off] of [[() => map.setProfile('performance'), () => map.setProfile('balanced')], ]) {
      await after(on);
      await page.waitForTimeout(1500);
      assert.equal((await stats()).fps, 0);
      await shot('still');
      await after(off);
    }
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.waitForTimeout(1500);
    assert.equal((await stats()).fps, 0);
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await page.waitForTimeout(500);
    assert.ok((await stats()).fps > 0);
  });
  await check('all of it comes back after the GPU was lost', async () => {
    const ask = () => page.evaluate(() => map.queryOverlays(map.project([74, 45])).length + map.queryOverlays(map.project([76.9, 43.5])).length);
    const before = await stats();
    assert.equal(await ask(), 2);
    await after((b) => (b === 'webgpu' ? window.device.destroy() : document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext()), backend);
    // Changed while there is no engine: kept as well.
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'idle') && map.stats().tiles > 0);
    assert.equal(await ask(), 2);
    const now = await stats();
    assert.ok(Math.abs(now.gpuMemory - before.gpuMemory) < 0.2 * before.gpuMemory, `${before.gpuMemory} ${now.gpuMemory}`);
    await page.waitForTimeout(500);
    assert.ok((await stats()).fps > 0, 'the wind blows');
    await shot('again');
  });
  await check('another type under the same id, wrong values, and nothing left', async () => {
    const texts = await page.evaluate(() => {
      const line = { type: 'line', color: '#f00', coordinates: [[74, 44], [74, 46]] };
      const say = (f) => { try { f(); return ''; } catch (e) { return e.name; } };
      map.setOverlay('ways', line);
      const as = [map.queryOverlays(map.project([74, 45.5])).map((h) => h.type), map.queryOverlays(map.project([70, 45])).length];
      map.setOverlay('ways', { type: 'flows', color: '#fff', coordinates: [[[68, 45], [80, 45]]] });
      as.push(map.queryOverlays(map.project([74, 45.5])).length, map.queryOverlays(map.project([72, 45])).map((h) => h.type));
      as.push(say(() => map.setOverlay('ways', { type: 'hexes', color: '#fff', cells: ['bad'], colors: ['#fff'] })), map.queryOverlays(map.project([72, 45])).length);
      as.push(say(() => map.setWind({ bounds: [0, 0, 1, 1], columns: 2, rows: 2, east: new Float32Array(3), north: new Float32Array(4) })));
      return as;
    });
    assert.deepEqual(texts, [['line'], 0, 0, ['flow'], 'TypeError', 1, 'TypeError']);
    await after(() => (map.setWind(null), ['cells', 'ways', 'warm'].forEach((id) => map.setOverlay(id, null))));
    assert.equal((await stats()).gpuMemory, empty);
    await page.waitForTimeout(1500);
    assert.equal((await stats()).fps, 0);
  });
  await page.evaluate(() => map.destroy());
} finally {
  // A lost device tells about itself in the console.
  const other = errors.filter((e) => !/lost|destroyed|context/i.test(e));
  if (other.length) (failed = true), console.log(other.join('\n'));
  await browser.close();
  server.kill();
}
process.exit(failed ? 1 : 0);
