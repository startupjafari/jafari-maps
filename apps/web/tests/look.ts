import AxeBuilder from '@axe-core/playwright';
import { expect, type Page } from '@playwright/test';

export const THEMES = ['dark', 'light'] as const;
/** A phone, a tablet and a wide screen. */
export const SIZES = [[390, 844], [820, 1180], [1920, 1080]] as const;

/** WCAG 2.2 AA by axe, 44 px targets, nothing wider than the screen. With SHOTS a picture is left there. */
export async function look(page: Page, name: string) {
  // After a change of the width the sheet of a phone finds its height, and the buttons stand by it: only what stands still is judged.
  let before = '';
  for (let i = 0; i < 20; i++) {
    const now = await page.evaluate(() => JSON.stringify(document.getElementById('sheet')?.getBoundingClientRect() ?? null));
    if (now === before) break;
    before = now;
    await page.waitForTimeout(200);
  }
  // A window that is still fading in has pale text. Endless ones, a spinner, are not waited for.
  await page.evaluate(() => Promise.allSettled(document.getAnimations().filter((a) => a.effect?.getComputedTiming().endTime !== Infinity).map((a) => a.finished)));
  const { violations } = await new AxeBuilder({ page })
    // Results on the map may overlap; each has an equal target in the list (WCAG 2.5.8, "Equivalent").
    .exclude('.pin--dot')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(violations.map((v) => `${name}: ${v.id} ${v.nodes.map((n) => n.target.join(' ')).slice(0, 4)}`)).toEqual([]);
  const small = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>('button, input:not([type=file]), [role=option]')]
      .filter((e) => e.checkVisibility() && !e.closest('[inert]'))
      .map((e) => [e, e.getBoundingClientRect()] as const)
      // The grip is a thin strip, but the whole sheet header drags.
      .filter(([e, r]) => (r.width < 43.5 || r.height < 43.5) && !e.matches('.sheet__grip, .pin--dot'))
      .map(([e, r]) => `${e.className} ${e.getAttribute('aria-label') ?? e.textContent} ${Math.round(r.width)}×${Math.round(r.height)}`),
  );
  expect(small, name).toEqual([]);
  const wide = await page.evaluate(() => [...document.querySelectorAll('.jm-dialog__body, #sheet, dialog[open]')].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.className));
  expect(wide, `${name}: scrolls sideways`).toEqual([]);
  if (process.env.SHOTS) {
    const theme = await page.evaluate(() => (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'));
    await page.screenshot({ path: `${process.env.SHOTS}/${name}-${theme}-${page.viewportSize()!.width}.png` });
  }
}
