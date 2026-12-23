import { globSync } from 'node:fs';
import { homedir } from 'node:os';
import { defineConfig } from '@playwright/test';

/** Any installed headless shell will do: its revision need not match Playwright's. */
const shell = globSync(`${homedir()}/.cache/ms-playwright/chromium_headless_shell-*/**/{chrome-headless-shell,headless_shell}`).at(-1);

export default defineConfig({
  testDir: './tests',
  // The engine draws on the CPU here: several maps at once only slow each other down.
  workers: 1,
  timeout: 180_000,
  expect: { timeout: 30_000 },
  reporter: 'list',
  use: {
    // Otherwise a missing button waits for the whole test.
    actionTimeout: 30_000,
    baseURL: process.env.BASE_URL ?? 'http://127.0.0.1:9210',
    locale: 'ru-RU',
    colorScheme: 'dark',
    viewport: { width: 1080, height: 720 },
    launchOptions: {
      executablePath: process.env.CHROMIUM_PATH ?? shell,
      args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'],
    },
  },
});
