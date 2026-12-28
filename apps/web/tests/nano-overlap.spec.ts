import { expect, type Page, test } from '@playwright/test';

/* Nothing on the screen may lie on something else: the weather, its time, the line and the card of Nano, the buttons of the map. */
const PLATES = ['.tools', '.search', '.over', '.time-dock', '.nano__panel', '.nano__line', '.nano__samples button', '.controls__group', '.nano__do > *'];

const overlaps = (page: Page) =>
  page.evaluate((plates) => {
    const seen = plates.flatMap((s) =>
      [...document.querySelectorAll<HTMLElement>(s)].flatMap((e) => {
        const c = getComputedStyle(e);
        let { left, top, right, bottom } = e.getBoundingClientRect();
        // What is scrolled away is not seen.
        for (let p = e.parentElement; p; p = p.parentElement) {
          if (getComputedStyle(p).overflowY === 'visible') continue;
          const b = p.getBoundingClientRect();
          [left, top, right, bottom] = [Math.max(left, b.left), Math.max(top, b.top), Math.min(right, b.right), Math.min(bottom, b.bottom)];
        }
        return c.visibility === 'hidden' || right - left < 4 || bottom - top < 4 ? [] : [{ e, s, left, top, right, bottom }];
      }),
    );
    return seen.flatMap((a, i) => seen.slice(i + 1).filter((b) => !a.e.contains(b.e) && !b.e.contains(a.e) && Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1).map((b) => `${a.s} × ${b.s}`));
  }, PLATES);

for (const [width, height] of [[740, 700], [1024, 700], [1280, 720], [1920, 1080], [412, 860]] as const)
  test(`nothing lies on anything: ${width}×${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.goto('/#at=43.24,76.92,6');
    await page.getByRole('button', { name: /^Погода/ }).first().click();
    await expect(page.locator('.time-dock')).toBeVisible();
    expect(await overlaps(page)).toEqual([]);
    // Before the forecast is there, the button opens its sheet, and on a phone the buttons of the map wait until it is closed.
    const sheet = page.locator('.sheet').getByRole('button', { name: 'Закрыть', exact: true });
    await expect(async () => {
      if (await sheet.isVisible()) await sheet.click({ timeout: 1000 });
      await expect(page.locator('#mode-nano')).toBeVisible({ timeout: 1000 });
    }).toPass();
    await page.locator('#mode-nano').click();
    await expect(page.locator('#nano-input')).toBeVisible();
    await expect.poll(() => overlaps(page)).toEqual([]);
    await page.locator('#nano-input').fill('Какая погода в Лондоне?');
    await page.keyboard.press('Enter');
    await expect(page.locator('.nano__answer').getByRole('heading').first()).toContainText('Лондон', { timeout: 60_000 });
    await expect(page.locator('.nano')).toHaveAttribute('data-phase', 'done', { timeout: 60_000 });
    await expect.poll(() => overlaps(page)).toEqual([]);
    // Many buttons with words.
    await page.locator('#nano-input').fill('ближайшая аптека в Алматы');
    await page.keyboard.press('Enter');
    await expect(page.locator('.nano__answer').getByRole('button', { name: 'Маршрут' })).toBeVisible({ timeout: 60_000 });
    await expect.poll(() => overlaps(page)).toEqual([]);
  });
