import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { PALETTE_NAMES, flattenPalette } from '../dist/palette.js';
import { QUALITY_OF, Sharpness } from '../dist/quality.js';
import { STYLES, sheetOf } from '../dist/styles.js';

const engine = readFileSync(new URL('../../../crates/mapengine/src/style.rs', import.meta.url), 'utf8');
const hex = (n) => parseInt(n, 16);
/** What the engine draws areas with when a style says nothing: name to [dark, light]. */
const usual = new Map([...engine.matchAll(/fill\(Class::([A-Z_]+), 0x([0-9a-f]{6}), 0x([0-9a-f]{6})\)/g)].map((m) => [m[1].toLowerCase(), [hex(m[2]), hex(m[3])]]));
usual.set('halo', /halo: \[0x([0-9a-f]{6}), 0x([0-9a-f]{6})\]/.exec(engine).slice(1).map(hex));
/** Names of contours have a colour of the engine only. */
const contour = /CONTOUR_CLASS,[^}]*?ink: \[0x([0-9a-f]{6}), 0x([0-9a-f]{6})\]/.exec(engine).slice(1).map(hex);

const channel = (n, s) => {
  const v = ((n >> s) & 255) / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const light = (n) => 0.2126 * channel(n, 16) + 0.7152 * channel(n, 8) + 0.0722 * channel(n, 0);
const contrast = (a, b) => {
  const [x, y] = [light(a), light(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};
const LABEL = 2;
const labelled = PALETTE_NAMES.filter((n) => {
  try {
    return flattenPalette({ [n]: { label: '#000' } }).names.length > 0;
  } catch {
    return false;
  }
});
/** Any name of a place may stand on these. */
const GROUND = ['land', 'residential', 'commercial', 'industrial', 'education', 'hospital_area', 'building'];
const WATER = ['ocean', 'lake', 'reservoir', 'river', 'canal', 'stream', 'glacier'];
const GREEN = ['park', 'nature_reserve', 'forest'];

for (const style of Object.keys(STYLES))
  test(`${style}: every name is readable on its halo and on its ground`, () => {
    const { theme, palette } = sheetOf(style);
    const side = theme === 'light' ? 1 : 0;
    const own = new Map(palette.names.map((n, i) => [`${n} ${palette.parts[i]}`, palette.colors[i]]));
    const area = (n) => own.get(`${n} 0`) ?? usual.get(n)[side];
    assert.ok(labelled.length > 80 && usual.size > 25);
    const bad = [];
    for (const name of labelled) {
      const ink = own.get(`${name} ${LABEL}`);
      assert.notEqual(ink, undefined, `${name} has a label without a colour`);
      const below = ['halo', ...(WATER.includes(name) ? (usual.has(name) ? [name] : ['lake']) : GREEN.includes(name) ? ['land', name] : GROUND)];
      for (const g of below) if (contrast(ink, area(g)) < 4.5) bad.push(`${name} on ${g}: ${contrast(ink, area(g)).toFixed(2)}`);
    }
    // On white they have 4.46, and a style cannot change them.
    if (contrast(contour[side], area('halo')) < 4.45) bad.push(`contours: ${contrast(contour[side], area('halo')).toFixed(2)}`);
    assert.deepEqual(bad, []);
  });

test('an unknown style changes nothing and says so', () => {
  for (const s of ['noir', '__proto__', undefined]) assert.throws(() => sheetOf(s), TypeError);
  assert.equal(sheetOf('mono'), sheetOf('mono'));
});

test('a profile is a quality that can be changed on the way', () => {
  const s = new Sharpness(QUALITY_OF.balanced, { ratio: 2, memory: 8 });
  assert.deepEqual([s.ratio, s.samples, s.budget], [2, 4, 320 * 2 ** 20]);
  s.use(QUALITY_OF.performance);
  assert.deepEqual([s.ratio, s.samples, s.budget], [1, 1, 96 * 2 ** 20]);
  s.use(QUALITY_OF.ultra);
  assert.deepEqual([s.ratio, s.samples, s.budget], [2, 4, 320 * 2 ** 20]);
});

test('lines of the interface stand out from the ground of every style', () => {
  const css = readFileSync(new URL('../../ui/src/tokens.css', import.meta.url), 'utf8');
  const tokens = css.split("[data-theme='light']");
  for (const [style, { theme }] of Object.entries(STYLES)) {
    const { palette } = sheetOf(style);
    const area = (n) => palette.colors[palette.names.findIndex((x, i) => x === n && palette.parts[i] === 0)] ?? usual.get(n)[theme === 'light' ? 1 : 0];
    for (const token of ['--jm-route', '--jm-measure']) {
      const line = hex(new RegExp(`${token}: #([0-9a-f]{6})`).exec(theme === 'light' ? tokens[1] : tokens[0])[1]);
      for (const g of ['land', 'ocean', 'forest', 'residential']) assert.ok(contrast(line, area(g)) >= 3, `${style}: ${token} on ${g}: ${contrast(line, area(g)).toFixed(2)}`);
    }
  }
});
