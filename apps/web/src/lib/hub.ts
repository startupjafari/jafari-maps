import type { Bounds } from '@jafari/maps';
import { api } from './api';
import { datasetDate } from './data';
import type { DatasetVersion, DataSource, Job, RepoPackage } from './datacenter';
import { halves } from './geo';
import { anyName, type Names, type SourceState } from './sources';

/** `GET /api/v1/hub`: docs/API.md, "Data Hub". */
export const KINDS = ['map', 'terrain', 'layer'] as const;
export type HubKind = (typeof KINDS)[number];
/** In the order of the page: first what asks for something to be done. */
export const STATES = ['update', 'available', 'installed', 'unavailable'] as const;
export type HubState = (typeof STATES)[number];
export interface HubItem {
  id: string;
  kind: HubKind;
  names: Names;
  bbox: Bounds | null;
  /** To be downloaded; of what needs no download, what it takes on the disk. */
  bytes: number | null;
  version: string | null;
  installed: string | null;
  update: string | null;
  license: string;
  origin: 'repository' | 'source' | 'local' | null;
  state: HubState;
  reason: string | null;
  busy: boolean;
}
export interface Hub {
  items: HubItem[];
  repository: { configured: boolean; checked?: string; error?: string | null };
  disk: { total: number; free: number; reserve: number };
}
export interface HubFilter {
  q: string;
  group: HubKind | '';
  state: HubState | '';
  country: string;
  license: string;
  /** Bytes; 0: any size. */
  max: number;
  bbox: Bounds | null;
}
export const NO_FILTER: HubFilter = { q: '', group: '', state: '', country: '', license: '', max: 0, bbox: null };
/** As many as one order takes. */
export const MOST = 32;

/** What the server is asked for; an area over the 180th meridian is two questions. */
export function queriesOf(f: HubFilter): string[] {
  const p = new URLSearchParams();
  const add = (k: string, v: string) => v && p.set(k, v);
  add('q', f.q.trim().slice(0, 100));
  add('group', f.group);
  add('state', f.state);
  add('country', f.country);
  add('license', f.license);
  add('max_bytes', f.max ? String(f.max) : '');
  if (!f.bbox) return p.size ? [`?${p}`] : [''];
  return halves(f.bbox).map((b) => {
    p.set('bbox', b.map((x) => +x.toFixed(5)).join(','));
    return `?${p}`;
  });
}
export async function getHub(f: HubFilter, signal?: AbortSignal): Promise<Hub> {
  const [first, ...rest] = await Promise.all(queriesOf(f).map((q) => api<Hub>(`/hub${q}`, { signal })));
  const all = [first!, ...rest].flatMap((h) => h.items);
  return { ...first!, items: [...new Map(all.map((i) => [i.id, i])).values()] };
}
export const installHub = (ids: readonly string[]) => api<{ jobs: Job[]; sources: { source: string; error: string | null }[] }>('/hub/install', { method: 'POST', body: { ids } });

/** `map:kazakhstan` → `kazakhstan`. */
export const partOfId = (id: string) => id.slice(id.indexOf(':') + 1);
export const isSource = (i: Pick<HubItem, 'id'>) => i.id.startsWith('source:');
/** Whether an order for it does something. Data of a source can be asked for again at any time. */
export const canInstall = (i: HubItem) => !i.busy && (i.state === 'update' || i.state === 'available' || (isSource(i) && i.state === 'installed' && !i.reason));

/** Whose package it is, as an entry of the catalogue. */
export const itemOfPackage = (p: Pick<RepoPackage, 'kind' | 'id'>) => `${p.kind === 'map' ? 'map' : 'package'}:${p.id}`;

export interface Total {
  download: number;
  /** The most the disk needs, as the server counts it before it begins: what is downloaded and twice as much to unpack. */
  need: number;
  /** Sources: their size is known only once they are loaded. */
  unknown: number;
}
export function totalOf(items: readonly HubItem[], packages: readonly RepoPackage[] = []): Total {
  const out: Total = { download: 0, need: 0, unknown: 0 };
  const seen = new Set<string>();
  for (const i of items) {
    if (isSource(i)) {
      out.unknown++;
      continue;
    }
    // The heights of a country are a file of its map: the same packages.
    const key = i.kind === 'terrain' ? `map:${partOfId(i.id)}` : i.id;
    if (seen.has(key)) continue;
    seen.add(key);
    const bytes = i.bytes ?? 0;
    // Downloaded before: only the room to unpack is left to find.
    const here = packages.filter((p) => p.state === 'downloaded' && itemOfPackage(p) === key).reduce((n, p) => n + p.bytes, 0);
    out.download += bytes;
    out.need += 3 * bytes + 2 * here;
  }
  return out;
}

/** A series of layers has no name of its own: it is called by what is in it. */
export function named(items: readonly HubItem[], packages: readonly RepoPackage[], sources: readonly SourceState[]): HubItem[] {
  return items.map((i) => {
    if (Object.values(i.names).some(Boolean)) return i;
    const inside = packages.find((p) => itemOfPackage(p) === i.id && String(p.version) === i.version)?.layers ?? [];
    const all = inside.map((l) => {
      const id = typeof l === 'string' ? l : l.source;
      return { id, names: (typeof l !== 'string' && l.names) || sources.find((s) => s.definition.id === id)?.definition.names };
    });
    if (!all.length) return i;
    const names = Object.fromEntries((['kk', 'ru', 'en'] as const).map((lang) => [lang, all.map((l) => anyName(l.names, lang, l.id)).join(', ')]));
    return { ...i, names };
  });
}

/** A later version of the map that is on the disk and not in use: somebody went back, or never switched it on. */
export function setAside(i: HubItem, datasets: readonly DatasetVersion[]): string | null {
  if (i.kind === 'layer' || i.state !== 'installed') return null;
  const own = datasets.filter((d) => d.id === partOfId(i.id));
  const now = own.find((d) => d.current);
  const later = now && own.filter((d) => Date.parse(d.created) > Date.parse(now.created)).sort((a, b) => Date.parse(b.created) - Date.parse(a.created))[0];
  return later?.version ?? null;
}

/** Jobs that ended without what they were for, each with a reason of its own: an installation whose file never came only repeats that. */
export function failures(jobs: readonly Job[]): Job[] {
  const lost = (j: Job) => j.state === 'failed' || j.state === 'cancelled';
  return jobs.filter((j) => {
    if (!lost(j) || (j.kind !== 'download' && j.kind !== 'install')) return false;
    if (j.kind === 'download') return true;
    const [file] = jobs.filter((x) => x.kind === 'download' && x.target === j.target).sort((a, b) => Date.parse(b.created) - Date.parse(a.created));
    return !file || !lost(file);
  });
}

/** What an entry is made from: of what stands here, or of the package that is offered. Heights are one file of a map: only their own sources. */
export function madeFrom(i: HubItem, datasets: readonly DatasetVersion[], packages: readonly RepoPackage[]): DataSource[] {
  const own = partOfId(i.id);
  const here = i.kind === 'layer' || i.state !== 'installed' ? undefined : datasets.find((d) => d.id === own && d.current);
  const licenses = licensesOf(i.license);
  const fits = (list: readonly DataSource[] | undefined) => (i.kind === 'terrain' ? (list ?? []).filter((s) => licensesOf(s.license).every((l) => licenses.includes(l))) : [...(list ?? [])]);
  if (here) return fits(here.sources);
  const key = i.kind === 'layer' ? i.id : `map:${own}`;
  const offered = packages.filter((p) => itemOfPackage(p) === key && (i.kind === 'terrain' || String(p.version) === i.version));
  return offered.map((p) => fits(p.sources)).find((l) => l.length) ?? [];
}

/** What a licence expression is made of. */
export const licensesOf = (l: string) => l.split(' AND ').filter(Boolean);
export const licenseName = (l: string) => l.replace(/^LicenseRef-/, '');

interface Known {
  datasets: readonly DatasetVersion[];
  packages: readonly RepoPackage[];
  sources: readonly SourceState[];
}
/** The moment the data are of, milliseconds: of what is offered and of what is here. `null`: nobody tells it. */
export function datesOf(i: HubItem, known: Known): { next: number | null; now: number | null } {
  const id = partOfId(i.id);
  const at = (s: string | null | undefined) => (s ? Date.parse(s) || null : null);
  if (isSource(i)) {
    const c = known.sources.find((s) => s.definition.id === id)?.current;
    const now = c ? (c.observed ?? c.fetched) * 1000 : null;
    return { next: null, now };
  }
  const pack = (v: string | null) => (v ? known.packages.find((p) => itemOfPackage(p) === (i.kind === 'layer' ? i.id : `map:${id}`) && String(p.version) === v) : undefined);
  const ofPack = (p: RepoPackage | undefined) => at(p?.obtained) ?? at(p?.packed);
  if (i.kind === 'layer') return { next: i.state === 'installed' ? null : ofPack(pack(i.version)), now: ofPack(pack(i.installed)) };
  // The version of the heights is the edition of their model.
  if (i.kind === 'terrain') return { next: null, now: null };
  const osm = (list: { id: string; version: string }[] | undefined) => datasetDate(list?.find((s) => s.id === 'osm')?.version);
  const here = i.installed ? known.datasets.find((d) => d.id === id && d.version === i.installed) : undefined;
  const next = i.state === 'installed' ? undefined : pack(i.version);
  return { next: next ? (osm(next.sources) ?? ofPack(next)) : null, now: here ? (osm(here.sources) ?? at(here.created)) : null };
}
