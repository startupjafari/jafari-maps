/* The application must work with the internet cut off, so it may talk to its own server only:
 * no fonts, no CDN, no counters, no pictures from elsewhere. Every request of every screen is
 * looked at, whoever makes it: the page, a style sheet, the engine or its workers. */
import { type BrowserContext, expect, test } from '@playwright/test';
import { Fake } from './fake';

const AT = '#at=43.2389,76.9455,14';

/** Collects what went elsewhere, and lets none of it out. */
async function guard(context: BrowserContext, own: string) {
  const foreign: string[] = [];
  let all = 0;
  const local = (u: string) => /^(data|blob|about):/.test(u) || new URL(u).origin === own;
  context.on('request', (r) => {
    all += 1;
    if (!local(r.url())) foreign.push(`${r.resourceType()} ${r.url()}`);
  });
  context.on('page', (p) => p.on('websocket', (w) => foreign.push(`websocket ${w.url()}`)));
  await context.route((u) => !local(u.href), (r) => r.abort());
  return { foreign, count: () => all };
}

test('the guard itself notices a foreign request', async ({ context, baseURL }) => {
  const { foreign } = await guard(context, new URL(baseURL!).origin);
  const page = await context.newPage();
  await page.route('**/', (r) => r.fulfill({ contentType: 'text/html', body: '<link rel=stylesheet href="https://fonts.example/css"><img src="//cdn.example/a.png">' }));
  await page.goto('/');
  expect(foreign.map((x) => x.split(' ')[0]).sort()).toEqual(['image', 'stylesheet']);
});

test('no screen asks anyone but its own server', async ({ browser, baseURL }) => {
  test.setTimeout(400_000);
  const own = new URL(baseURL!).origin;
  const context = await browser.newContext({ locale: 'ru-RU', viewport: { width: 1440, height: 900 } });
  const { foreign, count } = await guard(context, own);
  const page = await context.newPage();
  page.setDefaultTimeout(30_000);
  const errors: string[] = [];
  page.on('console', (m) => /Content Security Policy|ERR_NAME_NOT_RESOLVED/.test(m.text()) && errors.push(m.text()));
  const fake = new Fake();
  await fake.install(page);

  const first = (await page.goto(`/${AT}`))!;
  const policy = first.headers()['content-security-policy'] ?? '';
  expect(policy, 'the browser is told to refuse foreign addresses too').toMatch(/default-src 'self'|connect-src 'self'/);
  expect(policy).not.toMatch(/https?:\/\/|\*/);
  const html = await first.text();
  expect(html).not.toMatch(/<(link|script|img|iframe)[^>]+(https?:)?\/\/\w/i);
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });

  const hashes = [
    `${AT}&p=search`, `${AT}&p=search&q=${encodeURIComponent('аптека')}`, `${AT}&here=43.2389,76.9455`, `${AT}&p=route&via=43.2380,76.9450;43.2600,76.9280`,
    `${AT}&p=measure`, `${AT}&p=layers&l=education,roadworks`, `${AT}&p=places`, `${AT}&p=view`, `${AT}&p=about`, '#admin=updates', '#admin=sources', '#admin=users', '#admin=keys', '#admin=audit',
  ];
  for (const h of hashes) {
    await page.evaluate((x) => (location.hash = x), h);
    await expect(page.locator(h.includes('admin') ? '.admin' : '#sheet')).toBeVisible();
    await expect(page.locator('.jm-skeleton')).toHaveCount(0);
  }
  await page.evaluate((x) => (location.hash = x), `${AT}&p=view`);
  // By name: some switches exist only while another one is on.
  const names = await page.locator('#sheet [role=switch]').allInnerTexts();
  let switched = 0;
  for (const name of names) {
    const tile = page.locator('#sheet').getByRole('switch', { name, exact: true });
    if ((await tile.count()) && (await tile.isEnabled())) {
      await tile.click();
      switched += 1;
    }
  }
  expect(switched).toBeGreaterThan(4);
  await page.getByRole('radio', { name: 'Глобус' }).click();
  for (const language of ['Қазақша', 'English', 'Русский']) {
    await page.locator('.quick').getByRole('combobox').click();
    await page.getByRole('option', { name: language }).click();
  }
  await page.waitForTimeout(3000);
  expect(foreign).toEqual([]);
  expect(errors).toEqual([]);
  expect(count(), 'the screens were really loaded').toBeGreaterThan(50);
  await context.close();
});
