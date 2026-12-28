// The divider, shows of the camera, slopes and higher mountains in a real browser; like browser.mjs:
//   JMAPS_TILES=…/tiles.jgf JMAPS_TERRAIN=…/terrain.jgf node test/scene.mjs [webgl2|webgpu] [directory for screenshots]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { globSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateSync } from 'node:zlib';
import { chromium } from 'playwright-core';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const repo = resolve(pkg, '../..');
const backend = process.argv[2] ?? 'webgl2';
const shots = process.argv[3];
const tiles = process.env.JMAPS_TILES ?? globSync(join(repo, '.deploy/data/datasets/kazakhstan/*/tiles.jgf'))[0];
const terrain = process.env.JMAPS_TERRAIN ?? join(repo, '.deploy/data/samples/terrain-almaty.jgf');
const port = Number(process.env.JMAPS_PORT ?? 9246);
const server = spawn(join(repo, 'target/release/examples/map_serve'), [tiles, pkg, String(port), terrain], { stdio: ['ignore', 'pipe', 'inherit'] });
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

/** A PNG of one colour. */
function png(rgba, side = 256) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(side, 0);
  head.writeUInt32BE(side, 4);
  head.set([8, 6], 8);
  const row = Buffer.concat([Buffer.from([0]), Buffer.from(Array(side).fill(rgba).flat())]);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(Array(side).fill(row)))), chunk('IEND', Buffer.alloc(0))]);
}

/** The colour of a place of the page. */
const pixel = async (x, y) => {
  const file = (await page.screenshot({ clip: { x, y, width: 1, height: 1 } })).toString('base64');
  return page.evaluate(async (f) => {
    const c = new OffscreenCanvas(1, 1).getContext('2d');
    c.drawImage(await createImageBitmap(await (await fetch(`data:image/png;base64,${f}`)).blob()), 0, 0);
    return [...c.getImageData(0, 0, 1, 1).data.slice(0, 3)];
  }, file);
};
const red = ([r, , b]) => r > b + 60;
const blue = ([r, , b]) => b > r + 60;
/** Red before, blue after. */
const pictures = () => {
  const of = (side) => ({ url: (z, x, y) => `/pictures/${side}/${z}/${x}/${y}`, minZoom: 0, maxZoom: 14, bounds: [20, -30, 140, 75], side });
  map.setImageOverlay('before', of('left'));
  map.setImageOverlay('after', of('right'));
};

try {
  await page.route('**/pictures/**', (r) => r.fulfill({ contentType: 'image/png', body: png(r.request().url().includes('/left/') ? [220, 30, 30, 255] : [30, 30, 220, 255]) }));
  await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&relief&lng=77.05&lat=43.12&zoom=11`);
  await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
  assert.equal(await page.evaluate(() => window.failure), undefined);
  await idle();
  await after(() => (map.setRelief({ shading: false, contours: false, surface: false }), map.setGroupVisible('labels', false), map.setGroupVisible('poi', false)));
  const empty = (await stats()).gpuMemory;

  await check('a divider on the plane, on mountains and on the globe', async () => {
    await after(pictures);
    for (const [name, look] of [
      ['plane', () => map.setCompare(0.5)],
      ['mountains', () => (map.setRelief({ surface: true }), map.jumpTo({ pitch: 60, bearing: 30 }))],
      ['globe', () => (map.setRelief({ surface: false }), map.setProjection('globe'), map.jumpTo({ zoom: 3, pitch: 0, bearing: 0 }))],
    ]) {
      await after(look);
      for (const y of [310, 450, name === 'globe' ? 300 : 590]) {
        const [left, right] = [await pixel(440, y), await pixel(460, y)];
        assert.ok(red(left) && blue(right), `${name} ${y}: ${left} ${right}`);
      }
      await shot(`compare-${name}`);
    }
    await after(() => map.setCompare(0));
    assert.ok(blue(await pixel(400, 310)));
    await after(() => map.setCompare(1));
    assert.ok(red(await pixel(500, 310)));
    await page.waitForTimeout(1200);
    assert.equal((await stats()).fps, 0);
    await after(() => (map.setProjection('mercator'), map.jumpTo({ zoom: 11 })));
  });
  await check('it stays after the GPU was lost and leaves nothing behind', async () => {
    await after(() => map.setCompare(0.25));
    await after((b) => (b === 'webgpu' ? window.device.destroy() : document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext()), backend);
    await page.waitForFunction(() => map.stats().tiles > 0);
    const [left, right] = [await pixel(215, 310), await pixel(235, 310)];
    assert.ok(red(left) && blue(right), `${left} ${right}`);
    await after(() => (map.setCompare(null), map.setImageOverlay('before', null), map.setImageOverlay('after', null)));
    const { gpuMemory } = await stats();
    assert.ok(gpuMemory < empty * 1.1, `${gpuMemory} ${empty}`);
    const wrong = await page.evaluate(() => [() => map.setCompare(2), () => map.setCompare(NaN), () => map.setCompare('0.5'), () => map.setCompare(), () => map.play([]), () => map.play([{ zoom: 99 }]), () => map.setRelief({ exaggeration: 4 })].map((f) => { try { f(); return ''; } catch (e) { return e.name; } }));
    assert.deepEqual(wrong, Array(7).fill('TypeError'));
  });
  await check('slopes and higher mountains', async () => {
    await after(() => (map.setRelief({ surface: true, shading: true }), map.jumpTo({ pitch: 65, zoom: 11, bearing: 160 })));
    await shot('mountains-1');
    const top = await page.evaluate(() => [map.project([77.08, 43.07])[1], map.elevation([77.08, 43.07])]);
    await after(() => map.setRelief({ exaggeration: 2.5, slopes: true }));
    await shot('mountains-2');
    const higher = await page.evaluate(() => [map.project([77.08, 43.07])[1], map.elevation([77.08, 43.07])]);
    assert.notEqual(higher[0], top[0]);
    assert.equal(higher[1], top[1]);
    assert.deepEqual(await page.evaluate(() => map.relief()), { shading: true, contours: false, surface: true, exaggeration: 2.5, slopes: true });
    await page.waitForTimeout(1200);
    assert.equal((await stats()).fps, 0);
    await after(() => (map.setRelief({ exaggeration: 1, slopes: false, surface: false, shading: false }), map.jumpTo({ pitch: 0, bearing: 0 })));
  });
  await check('a show goes from place to place, rests without frames and ends', async () => {
    const r = await page.evaluate(async () => {
      const seen = [];
      map.setProjection('globe');
      map.jumpTo({ center: [60, 30], zoom: 2, pitch: 0 });
      const zooms = [];
      const off = map.on('move', (c) => zooms.push(c.zoom));
      const p = map.play([{ center: [76.945, 43.238], zoom: 12, pitch: 50, ms: 2500, hold: 1800 }, { orbit: 90, hold: 600 }], { onShot: (i) => seen.push(i) });
      await new Promise((ok) => { const t = setInterval(() => map.camera().zoom === 12 && (clearInterval(t), ok()), 50); });
      await new Promise((ok) => setTimeout(ok, 1500));
      const { fps } = map.stats();
      const how = await p.done;
      off();
      return { seen, fps, how, zooms, c: map.camera() };
    });
    assert.deepEqual([r.seen, r.how], [[0, 1], 'finished']);
    assert.ok(r.fps <= 3, `${r.fps} frames while it stands`);
    assert.ok(Math.abs(r.c.bearing - 90) < 1e-6 && Math.abs(r.c.pitch - 50) < 1e-6 && r.c.zoom === 12, JSON.stringify(r.c));
    assert.ok(r.zooms.length > 5);
    await page.waitForFunction(() => map.stats().fps === 0 && !map.isMoving());
  });
  await check('a pause, a hand on the map, another call', async () => {
    const start = () => (window.show = map.play([{ center: [71.43, 51.13], zoom: 10, ms: 60_000 }]), window.show.done.then((h) => (window.how = h)), delete window.how);
    await page.evaluate(start);
    await page.waitForFunction(() => map.isMoving());
    await page.evaluate(() => show.pause(true));
    await page.waitForFunction(() => map.stats().fps === 0 && !map.isMoving());
    const at = await page.evaluate(() => map.camera());
    await page.evaluate(() => show.pause(false));
    await page.waitForFunction((z) => map.camera().center[1] !== z, at.center[1]);
    await page.mouse.move(450, 300);
    await page.mouse.down();
    await page.waitForFunction(() => window.how === 'stopped');
    await page.mouse.up();
    await page.evaluate(start);
    await page.evaluate(() => map.jumpTo({ zoom: 5 }));
    await page.waitForFunction(() => window.how === 'stopped');
    assert.equal(await page.evaluate(() => map.camera().zoom), 5);
    // Nobody waits for the end of a show for ever.
    await page.evaluate(start);
    await page.evaluate(() => map.destroy());
    await page.waitForFunction(() => window.how === 'stopped');
  });
} finally {
  // A lost device tells about itself in the console.
  const other = errors.filter((e) => !/lost|destroyed|context/i.test(e));
  if (other.length) (failed = true), console.log(other.join('\n'));
  await browser.close();
  server.kill();
}
process.exit(failed ? 1 : 0);
