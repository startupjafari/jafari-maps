// The small pictures of the themes in "Map view", taken from the map itself. Run again when the colours of a style change:
//   BASE_URL=http://127.0.0.1:9210 node scripts/previews.mjs [style …]
// The server needs heights of Almaty for `terrain` and `tactical`, and a picture from space for `satellite`: a style that would lack
// something is refused, its old picture stays.
import { globSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { chromium } from '@playwright/test';

const PLACES = { satellite: '43.3,77.05,8.4' };
const PLACE = '43.19,76.985,10.4';
const SIZE = { width: 220, height: 128 };
const all = ['midnight', 'light', 'satellite', 'tactical', 'terrain', 'mono'];
const wanted = process.argv.slice(2).length ? process.argv.slice(2) : all;

const executablePath = globSync(`${homedir()}/.cache/ms-playwright/chromium_headless_shell-*/**/{chrome-headless-shell,headless_shell}`).at(-1);
const browser = await chromium.launch({ executablePath, args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] });
for (const style of wanted) {
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 }, reducedMotion: 'reduce' });
  // Names would be of one language.
  await page.addInitScript(() => localStorage.setItem('jm.settings', JSON.stringify({ groups: { labels: false, poi: false } })));
  // Heights come only from a dataset that has them; pictures only from a server that has them.
  const used = new Set();
  page.on('response', (r) => r.status() === 200 && used.add(/\/(terrain|images)\//.exec(r.url())?.[1]));
  await page.goto(`${process.env.BASE_URL ?? 'http://127.0.0.1:9210'}/#at=${PLACES[style] ?? PLACE}&st=${style}`);
  await page.waitForSelector('.veil', { state: 'detached', timeout: 90_000 });
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(1500);
  const lacks = style === 'satellite' ? !used.has('images') : !used.has('terrain');
  if (lacks) {
    console.error(`${style}: the server has no ${style === 'satellite' ? 'picture from space' : 'heights'}, the old preview stays`);
    process.exitCode = 1;
  } else {
    const png = await page.screenshot({ clip: { x: 390, y: 286, ...SIZE } });
    const webp = await page.evaluate(async (src) => {
      const img = new Image();
      await new Promise((ok, fail) => Object.assign(img, { onload: ok, onerror: fail, src }));
      const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height });
      c.getContext('2d').drawImage(img, 0, 0);
      return c.toDataURL('image/webp', 0.85);
    }, `data:image/png;base64,${png.toString('base64')}`);
    writeFileSync(new URL(`../src/features/view/previews/${style}.webp`, import.meta.url), Buffer.from(webp.split(',')[1], 'base64'));
    console.log(style, Math.round((webp.length * 0.75) / 100) / 10, 'KB');
  }
  await page.close();
}
await browser.close();
