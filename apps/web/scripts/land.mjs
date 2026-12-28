// Writes src/features/start/land.ts: which dots of the globe on the loading screen are land.
// node scripts/land.mjs <ne_10m_ocean.shp> <ne_10m_lakes.shp>   (Natural Earth 5.1.1, public domain)
import { readFileSync, writeFileSync } from 'node:fs';

const ROWS = 120;
const rings = (path) => {
  const b = readFileSync(path);
  const out = [];
  for (let at = 100; at < b.length; ) {
    const size = b.readInt32BE(at + 4) * 2;
    const r = at + 8;
    if (b.readInt32LE(r) !== 0) {
      const [parts, points] = [b.readInt32LE(r + 36), b.readInt32LE(r + 40)];
      const xy = r + 44 + parts * 4;
      for (let p = 0; p < parts; p++) {
        const [from, to] = [b.readInt32LE(r + 44 + p * 4), p + 1 < parts ? b.readInt32LE(r + 48 + p * 4) : points];
        const ring = [];
        for (let i = from; i < to; i++) ring.push([b.readDoubleLE(xy + i * 16), b.readDoubleLE(xy + i * 16 + 8)]);
        out.push(ring);
      }
    }
    at = r + size;
  }
  return out;
};
/** Longitudes where the parallel enters or leaves the water, sorted: inside is between an odd and an even one. */
const crossings = (all, lat) => {
  const xs = [];
  for (const ring of all)
    for (let i = 1; i < ring.length; i++) {
      const [[x1, y1], [x2, y2]] = [ring[i - 1], ring[i]];
      if (y1 > lat !== y2 > lat) xs.push(x1 + ((lat - y1) / (y2 - y1)) * (x2 - x1));
    }
  return xs.sort((a, b) => a - b);
};
const inside = (xs, lon) => xs.filter((x) => x < lon).length % 2 === 1;

const [ocean, lakes] = process.argv.slice(2).map(rings);
const bits = [];
for (let row = 0; row < ROWS; row++) {
  const lat = 90 - ((row + 0.5) * 180) / ROWS;
  const n = Math.round(2 * ROWS * Math.cos((lat * Math.PI) / 180));
  const [sea, lake] = [crossings(ocean, lat), crossings(lakes, lat)];
  for (let i = 0; i < n; i++) {
    const lon = -180 + ((i + 0.5) * 360) / n;
    bits.push(!inside(sea, lon) && !inside(lake, lon));
  }
}
const bytes = Buffer.alloc(Math.ceil(bits.length / 8));
bits.forEach((b, i) => b && (bytes[i >> 3] |= 1 << (i & 7)));
writeFileSync(
  new URL('../src/features/start/land.ts', import.meta.url),
  `// Made by scripts/land.mjs from Natural Earth 5.1.1 (public domain). Do not edit.
/** Parallels from north to south; each has round(2 · ROWS · cos lat) dots from the 180th meridian to the east. */
export const ROWS = ${ROWS};
/** One bit for a dot, the lowest first: 1 is land. */
export const LAND = '${bytes.toString('base64')}';
`,
);
console.log(bits.length, 'dots,', bits.filter(Boolean).length, 'of them land');
