// Makes the small pictures of whole worlds that the map shows from afar (assets/*.jpg): plate carrée, 0° in the middle.
//   node scripts/worlds.mjs moon <lroc_color_16bit_srgb_8k.tif>
//   node scripts/worlds.mjs earth <blue-marble.sqlite>
// Both files are kept outside the repository; NOTICE.md tells where they come from.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath } from 'node:url';

const [W, H] = [1536, 768];
const [world, source] = process.argv.slice(2);
if (!['moon', 'earth'].includes(world) || !source) throw new Error('usage: worlds.mjs moon|earth <file>');
const out = resolve(dirname(fileURLToPath(import.meta.url)), '../assets', `${world}.jpg`);
const ffmpeg = (args, input) => execFileSync('ffmpeg', ['-v', 'error', '-y', ...args], { input, maxBuffer: 1 << 30 });
const save = ['-frames:v', '1', '-map_metadata', '-1', '-q:v', '4', out];

if (world === 'moon') {
  ffmpeg(['-i', source, '-vf', `scale=${W}:${H}:flags=area,format=yuvj420p`, ...save]);
} else {
  // Web Mercator tiles of zoom 3. Beyond 85° there are none: the mean colour of the last row, without its stripes.
  const n = 8;
  const S = n * 256;
  const db = new DatabaseSync(source, { readOnly: true });
  const all = db.prepare('SELECT x, y, data FROM tiles WHERE z = 3').all();
  if (all.length !== n * n) throw new Error(`${all.length} tiles of zoom 3 instead of ${n * n}`);
  const dir = mkdtempSync(join(tmpdir(), 'worlds-'));
  const plane = Buffer.alloc(S * S * 3);
  try {
    for (const t of all) {
      const file = join(dir, 't.jpg');
      writeFileSync(file, t.data);
      const rgb = ffmpeg(['-i', file, '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-']);
      for (let j = 0; j < 256; j++) rgb.copy(plane, ((t.y * 256 + j) * S + t.x * 256) * 3, j * 768, (j + 1) * 768);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  const px = Buffer.alloc(W * H * 3);
  const row = (lat) => {
    const y = (1 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / Math.PI) / 2;
    return Math.min(Math.max(y * S - 0.5, 0), S - 1.001);
  };
  const mean = (y) => [0, 1, 2].map((c) => {
    let sum = 0;
    for (let x = 0; x < S; x++) sum += plane[(y * S + x) * 3 + c];
    return sum / S;
  });
  const [north, south] = [mean(4), mean(S - 5)];
  // Every pixel is the mean of a few places in it.
  const K = 4;
  for (let j = 0; j < H; j++) {
    for (let i = 0; i < W; i++) {
      const sum = [0, 0, 0];
      for (let b = 0; b < K; b++) {
        const y = row(90 - ((j + (b + 0.5) / K) / H) * 180);
        const [y0, v] = [Math.floor(y), y % 1];
        for (let a = 0; a < K; a++) {
          const x = Math.min(Math.floor(((i + (a + 0.5) / K) / W) * S), S - 1);
          for (let c = 0; c < 3; c++) sum[c] += plane[(y0 * S + x) * 3 + c] * (1 - v) + plane[((y0 + 1) * S + x) * 3 + c] * v;
        }
      }
      const lat = 90 - ((j + 0.5) / H) * 180;
      const far = Math.min(Math.max((Math.abs(lat) - 83.5) / 1.5, 0), 1);
      const pole = lat > 0 ? north : south;
      for (let c = 0; c < 3; c++) px[(j * W + i) * 3 + c] = Math.round((sum[c] / (K * K)) * (1 - far) + pole[c] * far);
    }
  }
  ffmpeg(['-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', `${W}x${H}`, '-i', '-', ...save], px);
}
console.log(`${out}: ${(statSync(out).size / 1000).toFixed(0)} KB`);
