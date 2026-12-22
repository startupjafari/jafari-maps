/// <reference types="vitest/config" />
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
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

export default defineConfig({
  plugins: [react(), precompress()],
  // The engine loads its .wasm by a URL relative to its own module.
  optimizeDeps: { exclude: ['@jafari/maps'] },
  server: { port, strictPort: true, proxy },
  preview: { port, strictPort: true, proxy },
  build: { target: 'es2023', assetsInlineLimit: 0 },
  test: { environment: 'jsdom', include: ['src/**/*.test.{ts,tsx}'] },
});
