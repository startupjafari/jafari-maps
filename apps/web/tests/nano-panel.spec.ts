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
