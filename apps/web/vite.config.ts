/// <reference types="vitest/config" />
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';

const api = process.env.MAPS_API ?? 'http://127.0.0.1:9200';
const port = Number(process.env.PORT ?? 9210);
const proxy = { '/api': { target: api } };

/** Maps Server sends `<file>.br` or `<file>.gz` when it finds one next to the file. */
const precompress = (): Plugin => {
  let dir = '';
  return {
    name: 'precompress',
    apply: 'build',
    configResolved: (c) => void (dir = resolve(c.root, c.build.outDir)),
    closeBundle() {
      for (const name of readdirSync(dir, { recursive: true, encoding: 'utf8' })) {
        if (!/\.(js|css|html|svg|wasm|webmanifest)$/.test(name)) continue;
        const raw = readFileSync(join(dir, name));
        if (raw.length < 1024) continue;
        writeFileSync(join(dir, `${name}.br`), brotliCompressSync(raw, { params: { [constants.BROTLI_PARAM_SIZE_HINT]: raw.length } }));
        writeFileSync(join(dir, `${name}.gz`), gzipSync(raw, { level: 9 }));
      }
    },
  };
};

/** What `public/sw.js` keeps of the program for who has downloaded an area: every file with its size, and a name for the whole. */
const offlineList = (): Plugin => {
  let dir = '';
  return {
    name: 'offline-list',
    apply: 'build',
    configResolved: (c) => void (dir = resolve(c.root, c.build.outDir)),
    writeBundle() {
      const files = readdirSync(dir, { recursive: true, encoding: 'utf8' })
        .map((f) => f.replaceAll('\\', '/'))
        .filter((f) => /\.(js|css|svg|wasm|webmanifest|woff2?|png|webp|avif)$/.test(f) && f !== 'sw.js')
        .sort()
        .map((f) => ({ url: `/${f}`, size: statSync(join(dir, f)).size }));
      const id = createHash('sha256').update(JSON.stringify(files)).update(readFileSync(join(dir, 'index.html'))).digest('hex').slice(0, 16);
      writeFileSync(join(dir, 'offline.json'), JSON.stringify({ id, files }));
    },
  };
};

export default defineConfig({
  plugins: [react(), offlineList(), precompress()],
  // The engine loads its .wasm by a URL relative to its own module.
  optimizeDeps: { exclude: ['@jafari/maps'] },
  server: { port, strictPort: true, proxy },
  preview: { port, strictPort: true, proxy },
  build: { target: 'es2023', assetsInlineLimit: 0 },
  test: { environment: 'jsdom', include: ['src/**/*.test.{ts,tsx}'] },
});
