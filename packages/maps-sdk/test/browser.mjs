// The SDK in a real browser. Needs a built SDK and tiles:
//   JMAPS_TILES=…/tiles.jgf pnpm test:browser [webgl2|webgpu] [directory for screenshots]
// ONLY='sky|globe' runs the checks with such names; the first ones share a page and go together.
// Headless Chromium draws in software here: nothing about speed follows from this test.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, globSync, mkdirSync } from 'node:fs';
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
const serve = join(repo, 'target/release/examples/map_serve');
if (!tiles || !existsSync(serve)) throw new Error('set JMAPS_TILES and run: cargo build --release -p mapengine --example map_serve');
const port = Number(process.env.JMAPS_PORT ?? 9246);
const terrain = process.env.JMAPS_TERRAIN ?? join(repo, '.deploy/data/samples/terrain-almaty.jgf');
const server = spawn(serve, [tiles, pkg, String(port), ...(existsSync(terrain) ? [terrain] : [])], { stdio: ['ignore', 'pipe', 'inherit'] });
await new Promise((ok, fail) => (server.stdout.once('data', ok), server.once('exit', () => fail(new Error('the tile server stopped')))));

const executablePath = globSync(join(homedir(), '.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))[0];
const args = backend === 'webgpu'
  ? ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-webgpu-adapter=swiftshader', '--use-vulkan=swiftshader', '--use-angle=vulkan', '--ignore-gpu-blocklist']
  : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'];
process.on('exit', () => server.kill());
const browser = await chromium.launch({ executablePath, args });
const errors = [];
const hosts = new Set();
let failed = false;

async function open(query, size = { width: 1000, height: 700 }, scale = 1) {
  const page = await browser.newPage({ viewport: size, deviceScaleFactor: scale });
  page.on('request', (r) => /^(blob|data):/.test(r.url()) || hosts.add(new URL(r.url()).host));
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.addInitScript(() => {
    const make = globalThis.GPUAdapter?.prototype.requestDevice;
    if (make) GPUAdapter.prototype.requestDevice = async function (...a) { return (window.device = await make.apply(this, a)); };
  });
  await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&${query}`);
  await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
  assert.equal(await page.evaluate(() => window.failure), undefined);
  await idle(page);
  return page;
}
const idle = (page) => page.waitForFunction(() => window.events.some((e) => e[0] === 'idle'), null, { timeout: 120_000 });
const clear = (page) => page.evaluate(() => void (window.events = []));
const camera = (page) => page.evaluate(() => window.map.camera());
const events = (page, name) => page.evaluate((n) => window.events.filter((e) => e[0] === n).map((e) => e[1]), name);
const shot = (page, name) => shots && page.screenshot({ path: join(shots, `${backend}-${name}.png`) });
const near = (a, b, d, what) => assert.ok(Math.abs(a - b) <= d, `${what}: ${a} is not ${b}`);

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

const only = process.env.ONLY && new RegExp(process.env.ONLY);
async function check(name, f) {
  if (only && !only.test(name)) return;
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
  if (shots) mkdirSync(shots, { recursive: true });
  let page;
  await check('the map loads and stands still', async () => {
    page = await open('zoom=15.5');
    const s = await page.evaluate(() => window.map.stats());
    assert.equal(s.backend, backend);
    assert.ok(s.tiles > 0 && s.gpuMemory > 1e6 && s.frameMs > 0, JSON.stringify(s));
    await page.waitForTimeout(1200);
    assert.equal(await page.evaluate(() => window.map.stats().fps), 0);
    await shot(page, 'city');
  });
  await check('projection round trip', async () => {
    const p = await page.evaluate(() => window.map.project(window.map.unproject([123, 456])));
    near(p[0], 123, 0.01, 'x');
    near(p[1], 456, 0.01, 'y');
  });
  await check('dragging keeps the ground under the pointer', async () => {
    const before = await page.evaluate(() => window.map.unproject([600, 400]));
    await page.mouse.move(600, 400);
    await page.mouse.down();
    await page.mouse.move(500, 380, { steps: 5 });
    await page.waitForTimeout(200);
    const after = await page.evaluate(() => window.map.unproject([500, 380]));
    await page.mouse.up();
    near(after[0], before[0], 1e-6, 'lng');
    near(after[1], before[1], 1e-6, 'lat');
  });
  await check('the wheel zooms to the pointer', async () => {
    const before = await page.evaluate(() => [window.map.unproject([300, 200]), window.map.camera().zoom]);
    await clear(page);
    await page.mouse.move(300, 200);
    await page.mouse.wheel(0, -200);
    await page.waitForFunction((z) => window.map.camera().zoom > z + 0.63, before[1]);
    await idle(page);
    const after = await page.evaluate(() => [window.map.unproject([300, 200]), window.map.camera().zoom]);
    assert.ok(after[1] > before[1] + 0.4);
    near(after[0][0], before[0][0], 1e-6, 'lng');
    assert.ok((await events(page, 'moveend')).length > 0);
  });
  await check('a change of a single frame ends with idle too', async () => {
    for (const theme of ['light', 'dark']) {
      await clear(page);
      await page.evaluate((t) => window.map.setTheme(t), theme);
      await idle(page);
    }
  });
  await check('right button turns and tilts, keyboard resets', async () => {
    await page.mouse.move(500, 300);
    await page.mouse.down({ button: 'right' });
    await page.mouse.move(600, 200, { steps: 4 });
    await page.mouse.up({ button: 'right' });
    let c = await camera(page);
    near(c.bearing, 35, 1, 'bearing');
    near(c.pitch, 35, 1, 'pitch');
    await clear(page);
    await page.locator('[role=region]').focus();
    await page.keyboard.press('0');
    await idle(page);
    c = await camera(page);
    near(c.bearing, 0, 1e-6, 'bearing');
    near(c.pitch, 0, 1e-6, 'pitch');
    await page.keyboard.press('ArrowRight');
    await page.waitForFunction((lng) => window.map.camera().center[0] > lng, c.center[0], { timeout: 10_000 });
  });
  await check('two fingers zoom and turn', async () => {
    await page.evaluate(() => window.map.jumpTo({ zoom: 15, bearing: 0 }));
    await page.evaluate(() => {
      const el = document.querySelector('[role=region]');
      el.setPointerCapture = () => {};
      const fire = (type, id, x, y) => el.dispatchEvent(new PointerEvent(type, { pointerId: id, pointerType: 'touch', clientX: x, clientY: y, bubbles: true }));
      fire('pointerdown', 11, 400, 350);
      fire('pointerdown', 12, 600, 350);
      for (let i = 1; i <= 20; i++) {
        const a = (i / 20) * 0.6;
        const r = 100 + 5 * i;
        fire('pointermove', 11, 500 - r * Math.cos(a), 350 - r * Math.sin(a));
        fire('pointermove', 12, 500 + r * Math.cos(a), 350 + r * Math.sin(a));
      }
    });
    const c = await camera(page);
    near(c.zoom, 16, 0.12, 'zoom');
    assert.ok(c.bearing < -20 && c.bearing > -35, `bearing ${c.bearing}`);
    await page.evaluate(() => {
      const el = document.querySelector('[role=region]');
      for (const id of [11, 12]) el.dispatchEvent(new PointerEvent('pointercancel', { pointerId: id, pointerType: 'touch' }));
      window.map.jumpTo({ bearing: 0 });
    });
  });
  await check('click, double click and hover report features', async () => {
    await clear(page);
    await page.evaluate(() => window.map.jumpTo({ center: [76.945, 43.238], zoom: 16 }));
    await idle(page);
    const poi = await page.evaluate(() => {
      for (let y = 40; y < 660; y += 6)
        for (let x = 40; x < 960; x += 6) {
          const f = window.map.queryFeatures([x, y], 0)[0];
          if (f?.layer === 'poi' && f.name) return { x, y, f };
        }
    });
    assert.ok(poi, 'an organisation is visible');
    assert.match(poi.f.id, /^[nwro]\d+$/);
    await clear(page);
    await page.mouse.move(poi.x, poi.y, { steps: 2 });
    await page.waitForTimeout(150);
    assert.equal((await events(page, 'hover')).at(-1)?.id, poi.f.id);
    await page.mouse.click(poi.x, poi.y);
    const [click] = await events(page, 'click');
    assert.equal(click.features[0].id, poi.f.id);
    await page.mouse.click(500, 500, { button: 'right' });
    assert.equal((await events(page, 'contextmenu')).length, 1);
    const z = (await camera(page)).zoom;
    await clear(page);
    await page.mouse.dblclick(400, 300);
    await idle(page);
    assert.equal((await events(page, 'dblclick')).length, 1);
    near((await camera(page)).zoom, z + 1, 0.01, 'zoom');
  });
  await check('overlays, markers, padding and fitBounds', async () => {
    await clear(page);
    const drag = await page.evaluate(() => {
      const c = [76.945, 43.238];
      const line = Array.from({ length: 60 }, (_, i) => [c[0] - 0.01 + i * 0.00035, c[1] + Math.sin(i / 6) * 0.002]);
      map.setOverlay('route', { type: 'line', coordinates: line, color: '#6ca8ff', width: 7, outline: { color: '#ffffff', width: 2 }, order: 2 });
      map.setOverlay('area', { type: 'fill', coordinates: [[[76.94, 43.236], [76.95, 43.236], [76.95, 43.24], [76.94, 43.24]], [[76.943, 43.237], [76.947, 43.237], [76.947, 43.239], [76.943, 43.239]]], color: '#35c99a', opacity: 0.3, outline: { color: '#35c99a', width: 2 } });
      map.setOverlay('stops', { type: 'points', coordinates: [line[0], line[59]], color: '#ffffff', width: 12, outline: { color: '#6ca8ff', width: 3 }, order: 3 });
      const el = document.createElement('div');
      el.style.cssText = 'width:24px;height:24px;border-radius:50%;background:#f39a4a';
      window.marker = map.addMarker({ position: c, element: el, draggable: true, onDragEnd: (p) => (window.dropped = p) });
      map.setPadding({ left: 300 });
      map.fitBounds([76.93, 43.23, 76.96, 43.246], { padding: 20 });
      let threw = 0;
      try { map.setOverlay('bad', { type: 'line', coordinates: [[1, NaN]], color: '#fff' }); } catch { threw++; }
      try { map.setOverlay('bad', { type: 'line', coordinates: [[1, 2]], color: 'red;' }); } catch { threw++; }
      try { map.jumpTo({ zoom: NaN }); } catch { threw++; }
      return threw;
    });
    assert.equal(drag, 3);
    await idle(page);
    const [a, b, m] = await page.evaluate(() => [map.project([76.93, 43.246]), map.project([76.96, 43.23]), map.project([76.945, 43.238])]);
    assert.ok(a[0] > 318 && a[1] > 18 && b[0] < 982 && b[1] < 682, JSON.stringify([a, b]));
    await shot(page, 'overlays');
    await page.mouse.move(m[0], m[1]);
    await page.mouse.down();
    await page.mouse.move(m[0] + 50, m[1] + 30, { steps: 3 });
    await page.mouse.up();
    const [dropped, want] = await page.evaluate(([x, y]) => [window.dropped, map.unproject([x, y])], [m[0] + 50, m[1] + 30]);
    near(dropped[0], want[0], 1e-5, 'marker');
    await page.evaluate(() => (map.setPadding({}), map.setOverlay('area', null)));
  });
  await check('groups of points, opacity and palette survive a lost device', async () => {
    const look = await page.evaluate(() => {
      const c = map.camera().center;
      const points = Array.from({ length: 5000 }, (_, i) => [c[0] + (i % 100) * 1e-5, c[1] + Math.floor(i / 100) * 1e-5]);
      points.push([c[0] - 0.004, c[1]]);
      const t = performance.now();
      map.setOverlay('shops', { type: 'points', coordinates: points, color: '#3563e9', width: 14, cluster: { textColor: '#fff' } });
      const ms = performance.now() - t;
      map.setOverlayOpacity('shops', 0.8);
      map.setGroupOpacity('buildings', 0.4);
      map.setPalette({ dark: { land: '#402010', halo: '#000' } });
      let threw = 0;
      for (const f of [() => map.setPalette({ dark: { land: 'nope' } }), () => map.setGroupOpacity('x', 1), () => map.setGroupOpacity('poi', NaN), () => map.queryOverlays([NaN, 0])])
        try { f(); } catch (e) { threw += e instanceof TypeError; }
      return { ms, threw, center: c, ratio: map.stats().pixelRatio };
    });
    console.log(`     5001 points grouped in ${look.ms.toFixed(1)} ms`);
    assert.equal(look.threw, 4);
    assert.equal(look.ratio, 1);
    const query = (at) => page.evaluate((w) => map.queryOverlays(map.project(w), 40), at);
    const both = async () => {
      const hits = await query(look.center);
      assert.equal(hits[0].type, 'cluster');
      assert.equal(hits[0].overlay, 'shops');
      assert.ok(hits[0].zoom > (await camera(page)).zoom - 1 && hits[0].index === null);
      const [one] = await query([look.center[0] - 0.004, look.center[1]]);
      assert.deepEqual([one.type, one.index, one.count, one.zoom], ['point', 5000, 1, null]);
      near(one.position[0], look.center[0] - 0.004, 1e-9, 'point');
    };
    await clear(page);
    await page.waitForTimeout(600);
    await both();
    await shot(page, 'groups');
    await clear(page);
    if (backend === 'webgpu') await page.evaluate(() => window.device.destroy());
    else await page.evaluate(() => document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext());
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'gpu'));
    await idle(page);
    await both();
    await shot(page, 'groups-again');
    await page.evaluate(() => (map.setOverlay('shops', null), map.setPalette(null), map.setGroupOpacity('buildings', 1)));
    assert.deepEqual(await query(look.center), []);
  });
  await check('theme, language, groups and size', async () => {
    await clear(page);
    await page.evaluate(() => (map.setTheme('light'), map.setLanguage('kk'), map.setGroupVisible('poi', false), map.setBuildings3d(true), map.jumpTo({ zoom: 16.4, pitch: 60, bearing: 20 })));
    await page.setViewportSize({ width: 700, height: 900 });
    await idle(page);
    assert.equal(await page.evaluate(() => document.querySelector('canvas').width), 700);
    await shot(page, 'light-tilted');
  });
  await check('a style, its colours under those of the application, and the way back', async () => {
    const land = () => page.evaluate(async () => {
      await new Promise((r) => (window.map.on('idle', r), window.map.setBuildings3d(true)));
      return window.map.stats().ambient;
    });
    assert.equal(await land(), false);
    await clear(page);
    assert.match(await page.evaluate(() => { try { window.map.setStyle('noir'); } catch (e) { return String(e); } }), /TypeError/);
    for (const style of ['tactical', 'satellite', 'terrain', 'mono', 'midnight', 'light']) {
      await clear(page);
      await page.evaluate((s) => window.map.setStyle(s), style);
      await idle(page);
      await shot(page, `style-${style}`);
    }
    await page.evaluate(() => window.map.setTheme('dark'));
    for (const call of ['setCompare(0.5)', 'setWind(null)', 'play([])', 'setRelief({ slopes: true })', "setOverlay('f', { type: 'flows', color: '#fff', coordinates: [] })"])
      assert.match(await page.evaluate((c) => { try { return String(new Function('map', `map.${c}`)(window.map)); } catch (e) { return String(e); } }, call), /TypeError: not available/, call);
  });
  await check('a lost graphics device comes back with the same view', async () => {
    const before = await camera(page);
    await clear(page);
    await page.evaluate((b) => {
      if (b === 'webgpu') window.device.destroy();
      else document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext();
    }, backend);
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'gpu'));
    await idle(page);
    assert.ok((await page.evaluate(() => map.stats().tiles)) > 0);
    const after = await camera(page);
    near(after.center[0], before.center[0], 1e-9, 'lng');
    near(after.zoom, before.zoom, 1e-9, 'zoom');
    await shot(page, 'after-loss');
  });
  await check('calls during the recovery are kept', async () => {
    await clear(page);
    const moved = await page.evaluate(async (b) => {
      if (b === 'webgpu') window.device.destroy();
      else document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext();
      await new Promise((r) => map.on('error', r));
      map.jumpTo({ center: [71.43, 51.128], zoom: 14, pitch: 0, bearing: 0 });
      map.setTheme('dark');
      map.queryFeatures([10, 10]);
      map.project([71, 51]);
      return map.camera().zoom;
    }, backend);
    assert.equal(moved, 14);
    await idle(page);
    const c = await camera(page);
    near(c.center[0], 71.43, 1e-9, 'lng');
    near(c.zoom, 14, 1e-9, 'zoom');
    await shot(page, 'moved-while-lost');
  });
  await check('destroy leaves nothing behind', async () => {
    await page.evaluate(() => map.destroy());
    assert.equal(await page.evaluate(() => document.getElementById('map').childElementCount), 0);
    await page.close();
  });
  await check('ready marks, lines, areas and hidden classes', async () => {
    page = await open('zoom=15&lng=76.945&lat=43.238&theme=light');
    const found = await page.evaluate(() => {
      const c = map.camera().center;
      const at = (x, y) => [c[0] + x * 0.004, c[1] + y * 0.003];
      map.setOverlay('area', { type: 'fill', coordinates: [[[at(-2, -2), at(-1, -2), at(-1, -1), at(-2, -1)]], [[at(1, -2), at(2, -2), at(2, -1), at(1, -1)]]], color: '#fff', colors: ['#e0404080', '#40a04080'], outline: { color: '#333', width: 1 } });
      map.setOverlay('roads', { type: 'line', coordinates: [[at(-2, 1.5), at(2, 1.5)], [at(-2, 2), at(2, 2)]], color: '#fff', colors: ['#d03030', '#30a030'], width: 6 });
      const icons = ['school', 'cafe', 'plug', '', 'no such sign'];
      const set = () => map.setOverlay('marks', { type: 'points', coordinates: icons.map((_, i) => at(i - 2, 0)), color: '#3563e9', colors: ['#6d51c9', '#c2702a', '#2c8a62', '#1f8296', '#cf4650'], widths: [28, 28, 28, 28, 44], counts: [1, 1, 1, 1, 1234], icons, outline: { color: '#fff', width: 2 } });
      set();
      // Again and again while the camera moves.
      map.easeTo({ zoom: 15.2 }, 300);
      const timer = setInterval(set, 16);
      setTimeout(() => clearInterval(timer), 400);
      const q = (x, y) => map.queryOverlays(map.project(at(x, y)), 3)[0];
      return { mark: q(-2, 0), group: q(2, 0), line: q(0.3, 2), area: q(1.5, -1.5), none: q(0, -1.5) ?? null };
    });
    assert.deepEqual([found.mark.type, found.mark.index, found.mark.count, found.mark.zoom], ['point', 0, 1, null]);
    assert.deepEqual([found.group.type, found.group.index, found.group.count, found.group.zoom], ['cluster', 4, 1234, null]);
    assert.deepEqual([found.line.overlay, found.line.type, found.line.index], ['roads', 'line', 1]);
    assert.deepEqual([found.area.overlay, found.area.type, found.area.index, found.none], ['area', 'area', 1, null]);
    await page.waitForTimeout(700);
    await clear(page);
    await page.evaluate(() => map.setOverlay('last', { type: 'points', coordinates: [[76.945, 43.24]], color: '#000' }));
    await idle(page);
    const mark = await page.evaluate(() => map.project(map.queryOverlays(map.project([76.945, 43.238]), 3)[0].position));
    await page.mouse.move(mark[0], mark[1], { steps: 2 });
    await page.waitForFunction(() => document.querySelector('[role=region]').style.cursor === 'pointer');
    await shot(page, 'marks');
    const classes = await page.evaluate(() => {
      const all = () => new Set(Array.from({ length: 700 }, (_, i) => map.queryFeatures([(i % 35) * 28, Math.floor(i / 35) * 34], 3)).flat().map((f) => f.class));
      const before = all();
      map.setClassOpacity(['building', 'residential_road'], 0);
      let threw = 0;
      for (const bad of [['woods'], ['river', 'sky']]) try { map.setClassOpacity(bad, 0.5); } catch (e) { threw += e instanceof TypeError; }
      const after = all();
      return { before: before.has('building') && before.has('residential_road'), after: after.has('building') || after.has('residential_road'), threw };
    });
    assert.deepEqual(classes, { before: true, after: false, threw: 2 });
    await page.close();
  });
  await check('pictures from the server: new versions, gaps, a lost device, and the end', async () => {
    const page = await browser.newPage({ viewport: { width: 800, height: 500 } });
    page.on('pageerror', (e) => errors.push(String(e)));
    const asked = [];
    await page.route('**/api/v1/sources/**', async (r) => {
      const [, version, z, x, y] = /images\/(\w+)\/(\d+)\/(\d+)\/(\d+)$/.exec(r.request().url());
      asked.push({ version, z: +z });
      if (version === 'slow') await new Promise((ok) => setTimeout(ok, 1500));
      if ((+x + +y) % 4 === 0) return r.fulfill({ status: 204, body: '' }).catch(() => {});
      const body = version === 'bad' ? Buffer.from('not a picture') : png(version === '1' ? [220, 30, 30, 160] : [30, 60, 220, 160]);
      await r.fulfill({ status: 200, contentType: 'image/png', body }).catch(() => {});
    });
    await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&zoom=4&lng=67&lat=48&theme=light`);
    await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
    await idle(page);
    const show = (version, more = {}) => page.evaluate(([v, o]) => map.setImageOverlay('rain', { url: (z, x, y) => `/api/v1/sources/rain/images/${v}/${z}/${x}/${y}`, minZoom: 2, maxZoom: 5, bounds: [46.4, 40.5, 87.4, 55.5], ...o }), [version, more]);
    await clear(page);
    await show('1');
    await idle(page);
    assert.ok(asked.length > 0 && asked.every((a) => a.z >= 2 && a.z <= 5), JSON.stringify(asked));
    await shot(page, 'picture');
    const before = asked.length;
    await clear(page);
    await show('1', { opacity: 0.5 });
    await idle(page);
    assert.equal(asked.length, before, 'opacity asks for nothing');
    await clear(page);
    await show('2', { opacity: 1 });
    await idle(page);
    await page.evaluate(() => map.setProjection('globe'));
    await page.waitForTimeout(500);
    await shot(page, 'picture-globe');
    assert.deepEqual((await events(page, 'error')).map((e) => e.code), []);
    await clear(page);
    await show('bad');
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'tile'));
    assert.equal(await page.evaluate(() => { try { map.setImageOverlay('x', { url: () => 'https://elsewhere.org/a.png', minZoom: 0, maxZoom: 1, bounds: [0, 0, 1, 1] }); } catch (e) { return e instanceof TypeError; } }), true);
    await clear(page);
    await show('2');
    if (backend === 'webgl2') {
      await page.evaluate(() => document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext());
      await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'gpu'));
    }
    await idle(page);
    await shot(page, 'picture-again');
    await show('slow');
    await page.waitForTimeout(100);
    await page.evaluate(() => map.destroy());
    await page.waitForTimeout(1700);
    await page.close();
  });
  await check('damaged and missing tiles do not break the map', async () => {
    const page = await browser.newPage({ viewport: { width: 600, height: 400 } });
    let n = 0;
    await page.route('**/api/v1/tiles/**', (r) => {
      n++;
      if (n % 3 === 0) return r.fulfill({ status: 200, body: Buffer.from([9, 1, 2, 3, 4, 5]) });
      if (n % 3 === 1) return r.fulfill({ status: 503, body: '' });
      return r.continue();
    });
    await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&zoom=12`);
    await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
    await idle(page);
    const codes = (await events(page, 'error')).map((e) => e.code);
    assert.ok(codes.includes('tile') || codes.includes('network'), codes.join());
    await page.close();
  });
  await check('globe and phone', async () => {
    let p = await open('zoom=2.2&lng=68&lat=45&globe=1');
    await shot(p, 'globe');
    await p.close();
    p = await open('zoom=15&lng=71.43&lat=51.128&pitch=55&bearing=-20', { width: 390, height: 780 }, 3);
    await shot(p, 'phone');
    await p.close();
  });
  if (!existsSync(terrain)) console.log('skip relief: no terrain file');
  else {
    await check('relief: nothing is loaded until it is asked for', async () => {
      page = await browser.newPage({ viewport: { width: 700, height: 450 } });
      const asked = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
      page.on('request', (r) => r.url().includes('/terrain/') && asked.push(r.url()));
      await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&relief&zoom=12&lng=77.0806&lat=43.1283`);
      await page.waitForFunction(() => window.map || window.failure, null, { timeout: 60_000 });
      await idle(page);
      assert.equal(asked.length, 0);
      assert.equal(await page.evaluate(() => map.elevation([77.0806, 43.1283])), null);
      await clear(page);
      await page.evaluate(() => map.setRelief({ shading: true }));
      await idle(page);
      assert.ok(asked.length > 0 && asked.every((u) => /\/api\/v1\/terrain\/kazakhstan\/dev\/\d+\/\d+\/\d+$/.test(u)), asked[0]);
      assert.deepEqual(await page.evaluate(() => map.relief()), { shading: true, contours: false, surface: false });
      // The server gives 2289.9 m for this point.
      near(await page.evaluate(() => map.elevation([77.0806, 43.1283])), 2289.9, 2, 'elevation');
      assert.equal(await page.evaluate(() => map.elevation([70, 50])), null);
      await shot(page, 'shading');
    });
    await check('relief: contours', async () => {
      await clear(page);
      await page.evaluate(() => (map.setTheme('light'), map.setRelief({ contours: true })));
      await idle(page);
      await shot(page, 'contours');
      assert.deepEqual(await events(page, 'error'), []);
    });
    await check('relief: the raised surface', async () => {
      await clear(page);
      await page.evaluate(() => (map.setRelief({ surface: true }), map.jumpTo({ pitch: 60, bearing: 30 })));
      await idle(page);
      await page.waitForTimeout(300);
      await shot(page, 'surface');
      const p = await page.evaluate(() => map.project(map.unproject([360, 260])));
      near(p[0], 360, 0.1, 'x');
      near(p[1], 260, 0.1, 'y');
      const before = await page.evaluate(() => map.unproject([360, 260]));
      await page.mouse.move(360, 260);
      await page.mouse.down();
      await page.mouse.move(300, 290, { steps: 4 });
      const after = await page.evaluate((w) => map.project(w), before);
      await page.mouse.up();
      near(after[0], 300, 3, 'dragged x');
      near(after[1], 290, 3, 'dragged y');
    });
    await check('relief comes back after the device is lost', async () => {
      await clear(page);
      await page.evaluate((b) => {
        if (b === 'webgpu') map.jumpTo({ zoom: 12 });
        else document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext();
      }, backend);
      if (backend === 'webgl2') await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'gpu'));
      await idle(page);
      assert.equal(await page.evaluate(() => map.relief().surface), true);
      const c = await camera(page);
      assert.ok((await page.evaluate((w) => map.elevation(w), c.center)) > 500);
      await page.close();
    });
  }
  const sky = 'globe&lng=60&lat=20&zoom=1.4';
  await check('sky: day and night, the lights of the night, and no frames at rest', async () => {
    const page = await open(sky, { width: 500, height: 500 });
    const asked = [];
    await page.route('**/lights/**', (r) => (asked.push(r.request().url()), r.fulfill({ contentType: 'image/png', body: png([255, 220, 120, 255]) })));
    const set = async (code) => {
      await clear(page);
      await page.evaluate((c) => new Function('map', c)(window.map), code);
      await idle(page);
      return (await page.screenshot()).toString('base64');
    };
    const usual = await set('map.setBuildings3d(true)');
    const night = await set("map.setAtmosphere({ haze: true, stars: true, sun: new Date('2026-12-25T20:00Z') })");
    await page.waitForTimeout(400);
    assert.equal(await page.evaluate(() => events.filter((e) => e[0] === 'error').length), 0);
    await shot(page, 'sky-night');
    await set("map.setImageOverlay('lights', { url: (z, x, y) => `/lights/${z}/${x}/${y}`, minZoom: 0, maxZoom: 2, bounds: [-180, -85.06, 180, 85.06], light: 'night' })");
    await shot(page, 'sky-lights');
    const at = asked.length;
    assert.ok(at > 0);
    await page.waitForTimeout(1200);
    assert.deepEqual(await page.evaluate(() => { const s = map.stats(); return [s.fps, s.ambient]; }), [0, false], 'the sky stands still');
    const noon = await set("map.setAtmosphere({ sun: new Date('2026-12-25T08:00Z') })");
    await shot(page, 'sky-noon');
    assert.ok(night !== noon && noon !== usual);
    await page.evaluate(() => map.setImageOverlay('lights', null));
    assert.equal(await set("map.setAtmosphere({ haze: false, stars: false, sun: 'off' })"), usual, 'nothing is left');
    assert.deepEqual(await page.evaluate(() => map.atmosphere()), { stars: false, haze: false, sun: 'off', shadows: false });
    await page.evaluate(() => { for (const bad of [{ sun: new Date(NaN) }, { stars: 1 }, { sun: 'noon' }]) try { map.setAtmosphere(bad); events.push(['wrong', bad]); } catch {} });
    assert.equal((await events(page, 'wrong')).length, 0);
    await page.close();
  });
  await check('sky: the globe turns at the pace of the profile, idle comes once, a hand stops it', async () => {
    const page = await open(sky, { width: 300, height: 300 });
    // A whole turn first: afterwards nothing has to be loaded.
    for (const lng of [-60, 180, 60]) {
      await clear(page);
      await page.evaluate((l) => map.jumpTo({ center: [l, 20] }), lng);
      await idle(page);
    }
    await clear(page);
    await page.evaluate(() => map.setSpin(6));
    await page.waitForTimeout(2500);
    const run = await page.evaluate(() => ({ s: map.stats(), lng: map.camera().center[0], spin: map.spin(), moving: map.isMoving() }));
    assert.ok(run.s.ambient && run.moving && run.spin === 6 && run.lng < 58, JSON.stringify(run));
    assert.ok(run.s.fps > 0 && run.s.fps <= 32, `${run.s.fps} frames a second`);
    assert.ok((await events(page, 'idle')).length <= 1, 'the background is not a change');
    assert.equal((await events(page, 'moveend')).length, 0);
    await page.mouse.move(150, 150);
    await page.mouse.down();
    await page.mouse.up();
    await page.waitForTimeout(1500);
    assert.deepEqual(await page.evaluate(() => [map.spin(), map.stats().fps, map.stats().ambient]), [0, 0, false]);
    assert.equal((await events(page, 'moveend')).length, 1);

    // Out of sight.
    const lng = () => page.evaluate(() => map.camera().center[0]);
    await page.evaluate(() => (map.setSpin(6), (document.getElementById('map').style.left = '5000px')));
    await page.waitForTimeout(400);
    const hidden = await lng();
    await page.waitForTimeout(500);
    assert.equal(await lng(), hidden);
    await page.evaluate(() => void (document.getElementById('map').style.left = '0'));
    await page.waitForTimeout(500);
    assert.ok((await lng()) < hidden, 'it goes on');
    await page.evaluate(() => map.setProfile('performance'));
    await page.waitForTimeout(1500);
    assert.deepEqual(await page.evaluate(() => [map.stats().fps, map.stats().ambient]), [0, false]);
    await page.close();
  });
  await check('sky: nobody touches anything for five minutes', async () => {
    const page = await browser.newPage({ viewport: { width: 200, height: 200 } });
    await page.clock.install();
    await page.goto(`http://127.0.0.1:${port}/test/page.html?backend=${backend}&${sky}`);
    // Until it is made, the name belongs to its box in the page.
    await page.waitForFunction(() => window.map?.setSpin || window.failure, null, { timeout: 60_000 });
    await page.evaluate(() => map.setSpin(1));
    await page.clock.runFor(1000);
    assert.equal(await page.evaluate(() => map.stats().ambient), true);
    await page.clock.fastForward(301_000);
    assert.equal(await page.evaluate(() => map.stats().ambient), false);
    assert.equal(await page.evaluate(() => map.spin()), 1);
    await page.mouse.move(50, 50);
    assert.equal(await page.evaluate(() => map.stats().ambient), true);
    await page.close();
  });
  await check('sky: it comes back after the device is lost', async () => {
    const page = await open(sky, { width: 300, height: 300 });
    await clear(page);
    await page.evaluate(() => map.setAtmosphere({ haze: true, stars: true, sun: new Date('2026-12-25T14:00Z') }));
    await idle(page);
    await page.waitForTimeout(500);
    const before = (await page.screenshot()).toString('base64');
    await clear(page);
    await page.evaluate((b) => {
      if (b === 'webgpu') window.device.destroy();
      else document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext();
    }, backend);
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'gpu'));
    await idle(page);
    await page.waitForTimeout(500);
    assert.equal((await page.screenshot()).toString('base64'), before);
    await page.close();
  });
  await check('city: shadows, a whole building selected, colours by height, and back again', async () => {
    const page = await open('zoom=16.4&pitch=55&theme=light', { width: 700, height: 500 });
    const picture = async () => createHash('sha256').update(await page.screenshot()).digest('hex');
    const set = async (code) => {
      await clear(page);
      await page.evaluate((c) => new Function('map', c)(window.map), code);
      await idle(page);
      await page.waitForTimeout(300);
      return picture();
    };
    // Which labels win depends on the order in which tiles arrive.
    const usual = await set("for (const g of ['labels', 'poi', 'transit']) map.setGroupVisible(g, false)");
    const memory = () => page.evaluate(() => map.stats().gpuMemory);
    const before = await memory();
    // Shadows wait for a Sun.
    assert.equal(await set('map.setTheme("dark"); map.setTheme("light"); map.setAtmosphere({ shadows: true })'), usual);
    const lit = await set("map.setAtmosphere({ sun: new Date('2026-12-25T05:00Z') })");
    await shot(page, 'city-shadows');
    assert.notEqual(lit, usual);
    const more = (await memory()) - before;
    assert.ok(more > 8e6 && more < 9.5e6, `${more} bytes`);
    await page.waitForTimeout(1200);
    assert.deepEqual(await page.evaluate(() => [map.stats().fps, map.stats().ambient]), [0, false], 'shadows stand still');
    const id = await page.evaluate(() => {
      for (let y = 480; y > 100; y -= 10) for (let x = 20; x < 680; x += 20) {
        const f = map.queryFeatures([x, y], 0).find((o) => o.layer === 'building');
        if (f) return f.id;
      }
    });
    const selected = await set(`map.setSelected(['${id}'])`);
    await shot(page, 'city-selected');
    assert.notEqual(selected, lit);
    const colored = await set("map.setBuildingColors({ steps: [{ from: 0, color: '#f3d98b' }, { from: 20, color: '#983a6b' }], unknown: '#b9bfca' })");
    await shot(page, 'city-heights');
    assert.notEqual(colored, selected);
    for (const bad of ["setSelected(['x1'])", "setBuildingColors({ steps: [], unknown: '#fff' })"])
      assert.match(await page.evaluate((c) => { try { return String(new Function('map', `map.${c}`)(window.map)); } catch (e) { return String(e); } }, bad), /TypeError/, bad);

    // All of it is there again after the device is lost.
    await clear(page);
    await page.evaluate((b) => {
      if (b === 'webgpu') window.device.destroy();
      else document.querySelector('canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext();
    }, backend);
    await page.waitForFunction(() => window.events.some((e) => e[0] === 'error' && e[1].code === 'gpu'));
    await idle(page);
    await page.waitForTimeout(500);
    await shot(page, 'city-again');
    assert.equal(await picture(), colored);

    assert.equal(await set("map.setSelected([]); map.setBuildingColors(null); map.setAtmosphere({ sun: 'off', shadows: false })"), usual, 'nothing is left');
    await page.close();
  });
  await check('nothing outside the own server is asked', () => assert.deepEqual([...hosts], [`127.0.0.1:${port}`]));
  const real = errors.filter((e) => !/GroupMarkerNotSet|status of 503/.test(e));
  await check('no errors in the console', () => assert.deepEqual(real, []));
} finally {
  await browser.close();
  server.kill();
}
process.exitCode = failed ? 1 : 0;
