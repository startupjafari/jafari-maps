import type { Language } from '@jafari/maps';
import type { LayerAccess } from '../features/places/layers';
import { api } from './api';
import type { ServerMode } from './session';

/** Data Center: docs/P0_PLATFORM.md, section 6. */
export interface DataSource {
  id: string;
  version: string;
  license: string;
  attribution: string;
  url: string;
}
export interface DataFile {
  name: string;
  bytes: number;
}
type Names = Partial<Record<Language, string>>;
export interface DatasetVersion {
  id: string;
  version: string;
  names: Names;
  current: boolean;
  bytes: number;
  created: string;
  files: DataFile[];
  sources: DataSource[];
}
export interface DataStatus {
  mode: ServerMode;
  manageable: boolean;
  disk: { total: number; free: number };
  datasets: DatasetVersion[];
  trusted_keys: TrustedKey[];
}
/** mappackage::PackageInfo. */
export interface PackageInfo {
  id: string;
  dataset: string;
  version: string;
  created: string;
  names: Names;
  files: DataFile[];
  sources: DataSource[];
  /** The version this package adds to; without it the package is complete. */
  needs: string | null;
  /** Size of the dataset once installed. */
  unpacked: number;
  /** Fingerprint of the key it is signed with, and the name of that key if it is trusted here. */
  signer: string;
  trusted_by: string | null;
  /** Absent in packages made before 0.3: those are maps. */
  kind?: PackageKind;
  region?: string | null;
  bbox?: [number, number, number, number] | null;
  /** When the data was taken from its sources, and when the package was made. */
  obtained?: string | null;
  packed?: string | null;
  layers?: PackedLayer[];
}
export type PackageKind = 'map' | 'layers';
export interface PackedLayer {
  source: string;
  version: number;
  base: number | null;
  observed?: string | number | null;
  objects: number;
  names?: Names;
}
export interface LayerPreview {
  source: string;
  names?: Names;
  installed: number | null;
  incoming: number;
  base: number | null;
  added: number;
  changed: number;
  removed: number;
  objects?: number;
  /** Whom the layer is open to once installed; null: everyone who sees the map. */
  access?: LayerAccess | null;
  /** A source this server does not have, not one of the built-in. */
  new?: boolean;
  older: boolean;
  error: string | null;
}
/** What an installation would change; nothing is installed yet. */
export interface Preview {
  /** This very version of the map is on the disk. */
  already?: boolean;
  info: PackageInfo;
  installable: boolean;
  error: string | null;
  older: boolean;
  disk: { need: number; free: number };
  layers: LayerPreview[];
  map?: { installed: string | null; incoming: string; older: boolean } | null;
}
export interface RepoPackage {
  file: string;
  kind: PackageKind;
  id: string;
  version: string | number;
  base: string | number | null;
  bytes: number;
  packed: string;
  /** When the data was taken from its sources. */
  obtained?: string | null;
  sources?: DataSource[];
  region?: string | null;
  layers?: (string | { source: string; names?: Names })[];
  names?: Names;
  state: 'new' | 'downloaded' | 'installed' | 'needs_base';
}
export interface Updates {
  configured: boolean;
  url?: string | null;
  checked?: string | null;
  error?: string | null;
  /** Whether a token is kept for it; the token itself is never told. */
  token?: boolean;
  packages?: RepoPackage[];
}
export interface HistoryEntry {
  id: string | number;
  time: string;
  kind: PackageKind;
  action: 'install' | 'activate' | 'rollback' | 'delete';
  target: string;
  version: string | number | null;
  previous: string | number | null;
  actor: string | null;
  package: string | null;
  older: boolean;
  ok: boolean;
  error: string | null;
}
export interface TrustedKey {
  name: string;
  fingerprint: string;
}
export interface PackageFile {
  file: string;
  bytes: number;
  info: PackageInfo | null;
  error: string | null;
}
export interface Upload {
  id: string;
  file: string;
  bytes: number;
  offset: number;
}
/** A file with pictures of many days, `<data>/packages/*.sqlite`. */
export interface PictureFile {
  file: string;
  bytes: number;
  changed: string;
  error: string | null;
  layers: PictureFileLayer[];
  /** Sources these layers belong to. */
  sources: string[];
}
export interface PictureFileLayer {
  layer: string;
  days: number;
  /** `null`: pictures without a date. */
  first: string | null;
  last: string | null;
  tiles: number;
  bytes: number;
}
export type JobKind = 'install' | 'pictures' | 'cells' | 'verify' | 'export' | 'download';
export type JobState = 'queued' | 'running' | 'paused' | 'done' | 'failed' | 'cancelled';
export interface Job {
  id: string;
  kind: JobKind;
  target: string;
  state: JobState;
  done: number;
  total: number;
  error: string | null;
  created: string;
}
export type JobRequest =
  | { kind: 'install'; file: string; allow_older?: boolean; activate?: boolean }
  | { kind: 'pictures' | 'cells'; file: string; source: string }
  | { kind: 'download'; package: string }
  | { kind: 'verify'; dataset: string; version: string }
  | { kind: 'export'; dataset: string; version: string; files?: string[]; base?: string };

const at = (...parts: string[]) => parts.map(encodeURIComponent).join('/');

export const getStatus = (signal?: AbortSignal) => api<DataStatus>('/data/status', { signal });
export const getPackages = (signal?: AbortSignal) => api<PackageFile[]>('/data/packages', { signal });
export const getPictures = (signal?: AbortSignal) => api<PictureFile[]>('/data/pictures', { signal });
export const getJobs = (signal?: AbortSignal) => api<Job[]>('/data/jobs', { signal });
export const getUploads = (signal?: AbortSignal) => api<Upload[]>('/data/uploads', { signal });
export const startUpload = (file: string, bytes: number) => api<Upload>('/data/uploads', { method: 'POST', body: { file, bytes } });
export const putChunk = (id: string, offset: number, chunk: Blob, signal: AbortSignal) =>
  api<{ offset: number }>(`/data/uploads/${at(id)}?offset=${offset}`, { method: 'PUT', body: chunk, signal }).then((r) => r.offset);
export const deleteUpload = (id: string) => api<void>(`/data/uploads/${at(id)}`, { method: 'DELETE' });
export const deletePackage = (file: string) => api<void>(`/data/packages/${at(file)}`, { method: 'DELETE' });
export const startJob = (job: JobRequest) => api<Job>('/data/jobs', { method: 'POST', body: job });
export const steerJob = (id: string, what: 'pause' | 'resume' | 'cancel') => api<unknown>(`/data/jobs/${at(id)}/${what}`, { method: 'POST' });
export const activate = (id: string, version: string) => api<void>(`/data/datasets/${at(id, version)}/activate`, { method: 'POST' });
export const deleteVersion = (id: string, version: string) => api<void>(`/data/datasets/${at(id, version)}`, { method: 'DELETE' });

export const getPreview = (file: string, signal?: AbortSignal) => api<Preview>(`/data/packages/${at(file)}/preview`, { signal });
export const getUpdates = (signal?: AbortSignal) => api<Updates>('/data/updates', { signal });
export const putUpdatesToken = (token: string) => api<void>('/data/updates/token', { method: 'PUT', body: { token } });
export const deleteUpdatesToken = () => api<void>('/data/updates/token', { method: 'DELETE' });
export const getHistory = (signal?: AbortSignal) => api<HistoryEntry[]>('/data/history', { signal });
/** Reads the key and tells its fingerprint; nothing is trusted yet. */
export const readKey = (key: string, name?: string) => api<TrustedKey>('/data/trust', { method: 'POST', body: { key, ...(name && { name }), dry_run: true } });
export const trustKey = (key: string, name: string, password: string) => api<TrustedKey>('/data/trust', { method: 'POST', body: { key, name, password } });
export const distrustKey = (fingerprint: string, password: string) => api<void>(`/data/trust/${at(fingerprint)}`, { method: 'DELETE', body: { password } });

export const isLive = (j: Job) => j.state === 'queued' || j.state === 'running';

/** What a file of a dataset gives to the map; the name of a `*-<source>.jgf` file also tells whose it is. */
export function partOf(name: string): { part: 'tiles' | 'features' | 'search' | 'routing' | 'terrain' | 'report' | 'other'; source?: string } {
  const layer = /^(extra|search)-([a-z0-9_-]+)\.jgf$/.exec(name);
  if (layer) return { part: layer[1] === 'extra' ? 'features' : 'search', source: layer[2] };
  const parts = { 'tiles.jgf': 'tiles', 'features.jgf': 'features', 'search.jgf': 'search', 'graph.jgf': 'routing', 'terrain.jgf': 'terrain', 'fusion.json': 'report' } as const;
  return { part: parts[name as keyof typeof parts] ?? 'other' };
}

/** Why a previewed package cannot be installed right now: codes of `problems`. An older one can, but only on purpose. */
export function obstacle(p: Preview): string | null {
  if (!p.info.trusted_by) return 'untrusted';
  const code = p.error && p.error !== 'older' ? p.error : null;
  if (code) return code;
  if (p.disk.need > p.disk.free) return 'no_space';
  const layer = p.layers.find((l) => l.error && l.error !== 'older')?.error;
  if (layer) return layer;
  return p.installable || isOlder(p) ? null : 'unknown';
}
/** Layers cut to an area and packed whole take the place of all that is installed, outside the area too. */
export const replaced = (p: Preview) => (p.info.region || p.info.bbox ? p.layers.filter((l) => l.base === null && l.installed !== null && !l.error) : []);
export const isOlder = (p: Preview) => p.older || p.error === 'older' || !!p.map?.older || p.layers.some((l) => l.older);
