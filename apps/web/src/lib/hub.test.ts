import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { COUNTRY_CODES, countryName } from '../i18n/countries';
import { hubDict } from '../i18n/hub';
import en from '../i18n/en';
import kk from '../i18n/kk';
import ru from '../i18n/ru';
import type { DatasetVersion, Job, RepoPackage } from './datacenter';
import { canInstall, failures, type HubItem, itemOfPackage, licenseName, licensesOf, madeFrom, named, NO_FILTER, queriesOf, setAside, totalOf } from './hub';

const item = (o: Partial<HubItem> = {}): HubItem => ({
  id: 'map:monaco', kind: 'map', names: { en: 'Monaco' }, bbox: null, bytes: 100, version: '2', installed: null, update: null, license: 'ODbL-1.0', origin: 'repository', state: 'available', reason: null, busy: false, ...o,
});
const pack = (o: object) => ({ file: 'f.jmp', kind: 'map', id: 'monaco', version: '2', base: null, bytes: 100, state: 'new', layers: [], ...o }) as unknown as RepoPackage;
const job = (o: Partial<Job>) => ({ id: 'j', kind: 'download', target: 'a.jmp', state: 'done', done: 0, total: 1, error: null, created: '2026-12-25T08:00:00Z', ...o }) as Job;

describe('the filter', () => {
  it('asks only for what is set', () => {
    expect(queriesOf(NO_FILTER)).toEqual(['']);
    expect(queriesOf({ ...NO_FILTER, q: '  монако ', max: 10 })).toEqual([`?${new URLSearchParams({ q: 'монако', max_bytes: '10' })}`]);
  });
  it('asks twice about an area over the 180th meridian', () => {
    const boxes = queriesOf({ ...NO_FILTER, bbox: [170, -20, 190, -10] }).map((q) => new URLSearchParams(q).get('bbox'));
    expect(boxes).toEqual(['170,-20,180,-10', '-180,-20,-170,-10']);
  });
});

describe('an order', () => {
  it('counts the packages of a map and its heights once, three times over for the disk', () => {
    expect(totalOf([item(), item({ id: 'terrain:monaco', kind: 'terrain' }), item({ id: 'source:x', kind: 'layer', bytes: null })])).toEqual({ download: 100, need: 300, unknown: 1 });
  });
  it('still needs room to unpack what is downloaded', () => {
    expect(totalOf([item({ bytes: 0 })], [pack({ state: 'downloaded' })])).toEqual({ download: 0, need: 200, unknown: 0 });
  });
  it('is possible for what is offered and for sources that work', () => {
    expect(canInstall(item())).toBe(true);
    expect(canInstall(item({ busy: true }))).toBe(false);
    expect(canInstall(item({ state: 'installed' }))).toBe(false);
    expect(canInstall(item({ state: 'unavailable', reason: 'needs_base' }))).toBe(false);
    expect(canInstall(item({ id: 'source:x', state: 'installed' }))).toBe(true);
    expect(canInstall(item({ id: 'source:x', state: 'installed', reason: 'air_gapped' }))).toBe(false);
  });
});

describe('what is told about an entry', () => {
  it('a version set aside by going back', () => {
    const v = (version: string, created: string, current: boolean) => ({ id: 'monaco', version, created, current }) as DatasetVersion;
    const here = item({ state: 'installed', installed: '1' });
    expect(setAside(here, [v('1', '2026-12-14T00:00:00Z', true), v('2', '2026-12-24T00:00:00Z', false)])).toBe('2');
    expect(setAside(here, [v('1', '2026-12-14T00:00:00Z', true), v('0', '2026-12-01T00:00:00Z', false)])).toBeNull();
  });
  it('a failure once: by the download, not by the installation that waited for it', () => {
    const lost = [job({ id: 'd', state: 'failed', error: 'timeout' }), job({ id: 'i', kind: 'install', state: 'failed', error: 'io' })];
    expect(failures(lost).map((j) => j.id)).toEqual(['d']);
    expect(failures([job({ id: 'd' }), job({ id: 'i', kind: 'install', state: 'failed', error: 'no_space' })]).map((j) => j.id)).toEqual(['i']);
  });
  it('layers without a name are called by what is in them', () => {
    const p = pack({ kind: 'layers', id: 'pts', layers: [{ source: 'a', names: { ru: 'Точки', en: 'Points' } }] });
    expect(itemOfPackage(p)).toBe('package:pts');
    expect(named([item({ id: 'package:pts', kind: 'layer', names: {} })], [p], [])[0]!.names).toMatchObject({ ru: 'Точки', en: 'Points' });
  });
  it('heights by their own source, not by those of the map', () => {
    const osm = { id: 'osm', license: 'ODbL-1.0' };
    const dem = { id: 'copernicus-dem', license: 'LicenseRef-DEM' };
    const heights = item({ id: 'terrain:monaco', kind: 'terrain', license: 'LicenseRef-DEM' });
    expect(madeFrom(heights, [], [pack({ version: '1', sources: [osm] }), pack({ sources: [osm, dem] })])).toEqual([dem]);
    const here = [{ id: 'monaco', version: '1', current: true, sources: [osm, dem] }] as unknown as DatasetVersion[];
    expect(madeFrom({ ...heights, state: 'installed' }, here, [])).toEqual([dem]);
    expect(madeFrom(item({ state: 'installed' }), here, [])).toEqual([osm, dem]);
  });
  it('licences by their names', () => expect(licensesOf('LicenseRef-NaturalEarth-PublicDomain AND ODbL-1.0').map(licenseName)).toEqual(['NaturalEarth-PublicDomain', 'ODbL-1.0']));
});

describe('the words', () => {
  const flat = (o: object, path = ''): [string, unknown][] => Object.entries(o).flatMap(([k, v]) => (typeof v === 'object' ? flat(v as object, `${path}${k}.`) : [[path + k, v] as [string, unknown]]));
  it('are the same in three languages', () => {
    const keys = flat(hubDict.ru).map(([k]) => k);
    for (const lang of ['kk', 'en'] as const) expect(flat(hubDict[lang]).map(([k]) => k)).toEqual(keys);
    for (const lang of ['kk', 'ru', 'en'] as const) for (const [k, v] of flat(hubDict[lang])) expect(v, `${lang} ${k}`).not.toBe('');
    for (const [k, v] of flat(hubDict.en)) if (typeof v === 'string') expect(v, k).not.toMatch(/[а-яё]/i);
  });
  it('explain every reason of the server', () => {
    // docs/API.md, "Data Hub"
    const reasons = ['needs_base', 'not_active', 'not_offered', 'no_request', 'air_gapped', 'needs_key', 'needs_contact', 'needs_agreement', 'unavailable', 'license_forbids'];
    for (const [lang, d] of [['kk', kk], ['ru', ru], ['en', en]] as const) for (const r of reasons) expect(hubDict[lang].reasons[r] ?? (d.admin.sources.problems as Record<string, string>)[r], `${lang} ${r}`).toBeTruthy();
  });
  it('name every country of the registry', () => {
    const rust = readFileSync('../../crates/geosource/src/regions.rs', 'utf8');
    const codes = new Set([...rust.matchAll(/iso: &\[([^\]]*)\]/g)].flatMap((m) => [...m[1]!.matchAll(/"([A-Z]{2})"/g)].map((c) => c[1]!)));
    expect([...COUNTRY_CODES].sort()).toEqual([...codes].sort());
    for (const lang of ['kk', 'ru', 'en'] as const) for (const c of COUNTRY_CODES) expect(countryName(c, lang), `${lang} ${c}`).not.toBe(c);
  });
});
