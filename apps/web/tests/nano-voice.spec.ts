/* Jafari Nano hears and speaks. The microphone plays a file; what the server would hear and say is said here. */
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, type Page, type Request, test } from '@playwright/test';
import { look, THEMES } from './look';

const RATE = 16_000;
/** Two seconds of a loud tone after a second of silence, and silence to the end. */
function sound(loud: boolean): Buffer {
  const n = RATE * 20;
  const b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0);
  b.writeUInt32LE(36 + n * 2, 4);
  b.write('WAVEfmt ', 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(1, 22);
  b.writeUInt32LE(RATE, 24);
  b.writeUInt32LE(RATE * 2, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write('data', 36);
  b.writeUInt32LE(n * 2, 40);
  // Speech is never even: a steady tone is taken for noise and removed.
  if (loud) for (let i = RATE; i < RATE * 3; i++) b.writeInt16LE(Math.round(Math.sin(i * 0.17) * 14_000 * (0.55 + 0.45 * Math.sin(i / 640))), 44 + i * 2);
  return b;
}
const file = join(mkdtempSync(join(tmpdir(), 'nano-voice-')), 'speech.wav');
writeFileSync(file, sound(true));

test.use({
  permissions: ['microphone'],
  launchOptions: async ({ launchOptions }, use) => use({ ...launchOptions, args: [...(launchOptions.args ?? []), '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream', `--use-file-for-fake-audio-capture=${file}%noloop`, '--autoplay-policy=no-user-gesture-required'] }),
});

const nano = (p: Page) => p.locator('.nano');
const mic = (p: Page) => nano(p).getByRole('button', { name: 'Сказать голосом', exact: true });
const said = (r: Request) => (r.postDataJSON() as { text: string }).text;

interface Heard {
  sounds: Buffer[];
  spoken: string[];
}
async function open(page: Page, o: { listen?: string[]; speak?: string[]; unsure?: string[]; text?: string } = {}): Promise<Heard> {
  const heard: Heard = { sounds: [], spoken: [] };
  await page.route(/\/api\/v1\/assistant$/, (r) => r.fulfill({ json: { ready: true } }));
  await page.route(/\/api\/v1\/assistant\/plan$/, (r) => r.fulfill({ json: { plan: { do: 'fly', places: ['Астана'], topic: null }, ms: 900 } }));
  await page.route(/\/api\/v1\/voice$/, (r) => r.fulfill({ json: { listen: o.listen ?? ['kk', 'ru', 'en'], speak: o.speak ?? ['kk', 'ru', 'en'], unsure: o.unsure ?? [] } }));
  await page.route(/\/api\/v1\/voice\/listen\?lang=(ru|kk)$/, (r) => {
    heard.sounds.push(r.request().postDataBuffer()!);
    return r.fulfill({ json: { text: o.text ?? 'Лети в Астану', ms: 700 } });
  });
  await page.route(/\/api\/v1\/voice\/speak$/, (r) => {
    heard.spoken.push(said(r.request()));
    return r.fulfill({ contentType: 'audio/wav', body: sound(true) });
  });
  // What sounds now.
  await page.addInitScript(() => {
    const w = window as unknown as { sounding: number };
    w.sounding = 0;
    const { start, stop } = AudioBufferSourceNode.prototype;
    const on = new WeakSet<object>();
    AudioBufferSourceNode.prototype.start = function (...a) {
      on.add(this);
      w.sounding++;
      this.addEventListener('ended', () => on.delete(this) && w.sounding--);
      return start.apply(this, a);
    };
    AudioBufferSourceNode.prototype.stop = function (...a) {
      if (on.delete(this)) w.sounding--;
      return stop.apply(this, a);
    };
  });
  await page.goto('/#at=51.13,71.43,9');
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(page.locator('#nano-input')).toBeFocused();
  return heard;
}
const sounding = (page: Page) => page.evaluate(() => (window as unknown as { sounding: number }).sounding);

test('a spoken request becomes a flight, and its answer is read aloud', async ({ page }) => {
  const heard = await open(page);
  await expect(nano(page).getByRole('button', { name: 'Читать ответы вслух' })).toHaveAttribute('aria-pressed', 'false');
  await mic(page).click();
  await expect(nano(page).getByRole('status')).toHaveText(/Слушаю|Слышу/);
  // Nobody presses anything: it stops when the speech is over.
  await expect(nano(page).locator('.nano__said')).toHaveText('Лети в Астану', { timeout: 20_000 });
  const [wav] = heard.sounds;
  expect(wav!.subarray(0, 4).toString()).toBe('RIFF');
  expect([wav!.readUInt16LE(22), wav!.readUInt32LE(24), wav!.readUInt16LE(34)]).toEqual([1, RATE, 16]);
  const seconds = (wav!.length - 44) / 2 / RATE;
  expect(seconds).toBeGreaterThan(2);
  expect(seconds).toBeLessThan(8);
  await expect(nano(page)).toHaveAttribute('data-phase', 'show', { timeout: 20_000 });
  await expect.poll(() => heard.spoken.length, { timeout: 40_000 }).toBe(1);
  expect(heard.spoken[0]).toMatch(/^Астана\./);
  // Numbers go as words.
  expect(heard.spoken[0]).not.toMatch(/\d/);
  await expect.poll(() => sounding(page)).toBe(1);
  // First the voice falls silent, the camera goes on; then the camera stops.
  await page.keyboard.press('Escape');
  expect(await sounding(page)).toBe(0);
  await expect(nano(page)).toHaveAttribute('data-phase', 'show');
  await page.keyboard.press('Escape');
  await expect(nano(page)).toHaveAttribute('data-phase', 'done');
  await expect(nano(page)).toBeVisible();
});

test('a written request is answered in silence until the switch is on, and that is remembered', async ({ page }) => {
  const heard = await open(page);
  await page.locator('#nano-input').fill('Астана');
  await page.keyboard.press('Enter');
  await expect(nano(page)).toHaveAttribute('data-phase', 'show', { timeout: 20_000 });
  await expect(nano(page).locator('.nano__facts')).toBeVisible({ timeout: 40_000 });
  await page.waitForTimeout(1500);
  expect(heard.spoken).toEqual([]);
  await nano(page).getByRole('button', { name: 'Читать ответы вслух' }).click();
  await expect.poll(() => heard.spoken.length).toBe(1);
  await page.reload();
  await expect(page.getByText('Готовим карту')).toBeHidden({ timeout: 90_000 });
  await page.locator('#mode-nano').click();
  await expect(nano(page).getByRole('button', { name: 'Читать ответы вслух' })).toHaveAttribute('aria-pressed', 'true');
});

test('a camera that only moves does not repeat what was heard, and Escape ends the recording before the camera', async ({ page }) => {
  const heard = await open(page);
  await nano(page).getByRole('button', { name: 'Читать ответы вслух' }).click();
  await page.locator('#nano-input').fill('Астана');
  await page.keyboard.press('Enter');
  await expect.poll(() => heard.spoken.length, { timeout: 60_000 }).toBe(1);
  await expect(nano(page)).toHaveAttribute('data-phase', 'done', { timeout: 60_000 });
  await page.locator('#nano-input').fill('вокруг');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(1500);
  await mic(page).click();
  await expect(nano(page).locator('.voice__ear')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(nano(page).locator('.voice__ear')).toBeHidden();
  await expect(nano(page)).toBeVisible();
  await expect(nano(page).getByRole('heading', { name: 'Астана' })).toBeVisible();
  expect(heard.spoken).toHaveLength(1);
});

test('Escape stops only the listening', async ({ page }) => {
  const heard = await open(page);
  await mic(page).click();
  await expect(nano(page).locator('.voice__ear')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(nano(page).locator('.voice__ear')).toBeHidden();
  await expect(nano(page)).toBeVisible();
  await expect(mic(page)).toBeFocused();
  await page.waitForTimeout(6000);
  expect(heard.sounds).toEqual([]);
  await expect(nano(page).getByRole('alert')).toHaveCount(0);
});

test('without words nothing is sent, and it is said why', async ({ page }) => {
  await open(page, { text: '' });
  await mic(page).click();
  await expect(nano(page).getByRole('alert')).toHaveText(/Не разобрал слов/, { timeout: 20_000 });
  await expect(nano(page)).toHaveAttribute('data-phase', 'idle');
});

test('a refused microphone is explained', async ({ page }) => {
  await page.addInitScript(() => {
    navigator.mediaDevices.getUserMedia = () => Promise.reject(new DOMException('x', 'NotAllowedError'));
  });
  await open(page);
  await mic(page).click();
  await expect(nano(page).getByRole('alert')).toHaveText(/Браузеру запрещён микрофон/);
});

test('a server without a voice shows no buttons', async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(window, 'speechSynthesis', { value: undefined }));
  await open(page, { listen: [], speak: [] });
  await page.waitForTimeout(500);
  await expect(mic(page)).toHaveCount(0);
  await expect(nano(page).getByRole('button', { name: 'Читать ответы вслух' })).toHaveCount(0);
});

for (const theme of THEMES)
  test(`looks well: ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 390, height: 844 });
    await open(page);
    await look(page, `voice-idle-${theme}`);
    // Everything of the line fits, and the hint is whole.
    const cut = await page.locator('.nano__line').evaluate((l) => {
      const box = l.getBoundingClientRect();
      const t = l.querySelector('textarea')!;
      return [...l.querySelectorAll('button')].filter((b) => b.getBoundingClientRect().right > box.right || b.getBoundingClientRect().left < box.left).length + Number(t.scrollHeight > t.clientHeight + 1);
    });
    expect(cut).toBe(0);
    await expect(nano(page).locator('.nano__clip')).toBeVisible();
    await mic(page).click();
    await expect(nano(page).locator('.voice__ear')).toBeVisible();
    await look(page, `voice-listening-${theme}`);
  });

async function askInKazakh(page: Page) {
  await page.getByRole('combobox', { name: 'Язык' }).click();
  await page.getByRole('option', { name: 'Қазақша' }).click();
  await nano(page).getByRole('button', { name: 'Дауыспен айту', exact: true }).click();
}

test('Kazakh that is heard well is shown at once', async ({ page }) => {
  const heard = await open(page, { text: 'Астанаға ұш' });
  await askInKazakh(page);
  await expect(nano(page).locator('.nano__said')).toHaveText('Астанаға ұш', { timeout: 20_000 });
  await expect(nano(page)).toHaveAttribute('data-phase', 'show', { timeout: 20_000 });
  await expect(nano(page).getByRole('heading', { name: 'Астана' })).toBeVisible();
  expect(heard.sounds).toHaveLength(1);
});

test('a language that is heard badly is written down and waits for a person', async ({ page }) => {
  await open(page, { text: 'Астананы көрсет', unsure: ['kk'] });
  await askInKazakh(page);
  await expect(page.locator('#nano-input')).toHaveValue('Астананы көрсет', { timeout: 20_000 });
  await expect(nano(page).getByRole('alert')).toContainText('тексеріңіз');
  await expect(nano(page)).toHaveAttribute('data-phase', 'idle');
});
