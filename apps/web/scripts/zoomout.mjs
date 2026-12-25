// What is on the screen right after a fast zoom out from a country to the whole globe, over a slow network:
//   BASE_URL=http://127.0.0.1:9210 OUT=/tmp/shots node scripts/zoomout.mjs [style …]
// Writes a picture for each moment and counts the tiles that were asked for before the zoom out and after it.
import { globSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { chromium } from '@playwright/test';

const [base, out] = [process.env.BASE_URL ?? 'http://127.0.0.1:9210', process.env.OUT ?? 'zoomout'];
const DELAY = Number(process.env.DELAY ?? 1500);
const AT = process.env.AT ?? '48,67,7';
const [STEPS, PACE] = [Number(process.env.STEPS ?? 12), Number(process.env.PACE ?? 30)];
/** After the last step of the wheel, ms. */
const MOMENTS = (process.env.MOMENTS ?? '100,500,2000,6000').split(',').map(Number);
const styles = process.argv.slice(2).length ? process.argv.slice(2) : ['satellite', 'midnight'];
mkdirSync(out, { recursive: true });

const executablePath = globSync(`${homedir()}/.cache/ms-playwright/chromium_headless_shell-*/**/{chrome-headless-shell,headless_shell}`).at(-1);
const browser = await chromium.launch({ executablePath, args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] });
for (const style of styles) {
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 }, colorScheme: 'dark', locale: 'ru-RU' });
  await page.addInitScript(() =>
    localStorage.setItem('jm.settings', JSON.stringify({ projection: 'globe', atmosphere: { picture: true, haze: true }, groups: { labels: false, poi: false } })),
  );
  let slow = 0;
  const seen = [];
  await page.route(/\/(images|tiles|terrain)\/.*\d+\/\d+\/\d+/, async (route) => {
    const url = new URL(route.request().url());
    const m = /\/(?:sources|datasets)?\/?([^/]+)\/(images|tiles|terrain)\/.*?(\d+)\/\d+\/\d+$/.exec(url.pathname);
    seen.push({ what: m ? `${m[1]}/${m[2]}` : url.pathname, z: Number(m?.[3]), slow });
    if (slow) await new Promise((ok) => setTimeout(ok, slow));
    await route.continue().catch(() => {});
  });
  await page.goto(`${base}/#at=${AT}&st=${style}`);
  await page.waitForSelector('.veil', { state: 'detached', timeout: 90_000 });
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(2500);
  await page.screenshot({ path: `${out}/${style}-before.png` });
  slow = DELAY;
  await page.mouse.move(500, 350);
  for (let i = 0; i < STEPS; i++) {
    await page.mouse.wheel(0, 240);
    await page.waitForTimeout(PACE);
  }
  const start = Date.now();
  for (const ms of MOMENTS) {
    await page.waitForTimeout(Math.max(0, start + ms - Date.now()));
    const at = Date.now() - start;
    await page.screenshot({ path: `${out}/${style}-${ms}.png` });
    console.log(style, `${ms} ms (${at}…${Date.now() - start})`, new URL(page.url()).hash);
  }
  for (const late of [false, true]) {
    const count = {};
    for (const s of seen.filter((s) => !!s.slow === late)) (count[s.what] ??= {})[s.z] = (count[s.what][s.z] ?? 0) + 1;
    console.log(style, late ? 'after' : 'before', JSON.stringify(count));
  }
  await page.close();
}
await browser.close();
