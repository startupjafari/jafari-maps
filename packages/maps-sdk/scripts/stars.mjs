// Makes src/stars.ts from the USNO Bright Star Catalog (Zacharias et al. 2022, CC BY 4.0), see docs/P2_SOURCES.md:
//   node scripts/stars.mjs ubsc.tsv
// The table comes from VizieR, J/AJ/164/36, as tab-separated values:
//   …/viz-bin/asu-tsv?-source=J/AJ/164/36&-out.max=unlimited&-out=Hpmag&-out=B-V&-out=RA_ICRS&-out=DE_ICRS&-out=pmRA&-out=pmDE&-out=HIP
import { readFileSync, writeFileSync } from 'node:fs';

/** Of the positions in the catalogue, and the one they are brought to by the motion of the stars. */
const [FROM, TO] = [1991.25, 2025];
const rows = readFileSync(process.argv[2], 'utf8')
  .split('\n')
  .filter((l) => /^\s*-?\d/.test(l))
  .map((l) => l.split('\t').map((v) => Number(v)));
if (rows.length !== 1423) throw new Error(`the catalogue has 1423 stars, the file has ${rows.length}`);
const stars = rows.map(([m, tint, ra, dec, pmRa, pmDec]) => {
  if (![m, ra, dec, pmRa, pmDec].every(Number.isFinite)) throw new Error(`a damaged row: ${ra} ${dec}`);
  const step = (TO - FROM) / 3.6e6;
  // The motion in right ascension is given along the circle, not in the coordinate.
  return { m, tint: tint || 0, ra: ra + (pmRa * step) / Math.cos((dec * Math.PI) / 180), dec: dec + pmDec * step };
});
stars.sort((a, b) => a.m - b.m || a.ra - b.ra);
const out = Buffer.alloc(stars.length * 6);
const byte = (v) => Math.min(Math.max(Math.round(v), 0), 255);
stars.forEach((s, i) => {
  out.writeUInt16LE(Math.round((s.ra / 360) * 65536) & 65535, i * 6);
  out.writeInt16LE(Math.round((s.dec / 90) * 32767), i * 6 + 2);
  out[i * 6 + 4] = byte((s.m + 2) * 25);
  out[i * 6 + 5] = byte((s.tint + 0.5) * 60);
});
writeFileSync(new URL('../src/stars.ts', import.meta.url), `// Made by scripts/stars.mjs from the USNO Bright Star Catalog: N. Zacharias et al. 2022, AJ 164, 36, CC BY 4.0. Rounded and packed.
export const STARS = '${out.toString('base64')}';
`);
if (process.argv[3]) writeFileSync(process.argv[3], out);
console.log(`${stars.length} stars, ${out.length} bytes; to 4.5: ${stars.filter((s) => s.m <= 4.5).length}, to 6: ${stars.filter((s) => s.m <= 6).length}`);
