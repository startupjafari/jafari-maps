import { test, expect } from '@playwright/test';
test('tools and Nano take turns', async ({ page }) => {
  await page.goto('/#at=48,67,4');
  const nano = page.locator('#mode-nano'), panel = page.locator('.nano__panel');
  await nano.click(); await expect(panel).toBeVisible();
  await page.locator('#mode-layers').click();
  await expect(panel).toBeHidden(); await expect(page.locator('.sheet')).toBeVisible();
  await nano.click(); await expect(panel).toBeVisible(); await expect(page.locator('.sheet')).toHaveCount(0);
  await page.getByRole('button', { name: 'Что ты умеешь?' }).click();
  await expect(page.locator('.nano__answer')).toBeVisible({ timeout: 20000 });
  await nano.click(); await expect(panel).toHaveCount(0);
});

for (const [width, height] of [[1280, 800], [412, 860]] as const)
  test(`long words stay in the line, and the panel stays where it is: ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.goto('/#at=48,67,4');
    await page.locator('#mode-nano').click();
    const panel = page.locator('.nano__panel');
    await expect(panel).toBeVisible();
    await page.waitForTimeout(700);
    const box = (await panel.boundingBox())!;
    await page.locator('#nano-input').fill('s'.repeat(150));
    const inside = await panel.evaluate((p) => {
      const r = p.getBoundingClientRect();
      const out = [...p.querySelectorAll('.nano__line, .nano__line button, .nano__head button')].filter((e) => e.getBoundingClientRect().right > r.right || e.getBoundingClientRect().left < r.left);
      return { scrolled: p.scrollLeft, wide: p.scrollWidth - p.clientWidth, out: out.length };
    });
    expect(inside).toEqual({ scrolled: 0, wide: 0, out: 0 });
    // From the request to the answer it is on the screen in every frame, at the same place.
    await page.evaluate(() => {
      const seen: string[] = ((window as unknown as { seen: string[] }).seen = []);
      const look = () => {
        const p = document.querySelector<HTMLElement>('.nano__panel');
        const r = p?.getBoundingClientRect();
        seen.push(r && r.height > 0 ? `${Math.round(r.left)} ${Math.round(r.bottom)} ${getComputedStyle(p!).opacity}` : 'none');
        requestAnimationFrame(look);
      };
      look();
    });
    await page.locator('#nano-input').fill('лети в Астану');
    await page.keyboard.press('Enter');
    await expect(page.locator('.nano')).toHaveAttribute('data-phase', 'done', { timeout: 60_000 });
    await expect(page.locator('#nano-input')).toBeFocused();
    expect(await page.evaluate(() => [...new Set((window as unknown as { seen: string[] }).seen)])).toEqual([`${Math.round(box.x)} ${Math.round(box.y + box.height)} 1`]);
  });
