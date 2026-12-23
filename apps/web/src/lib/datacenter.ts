import type { Language } from '@jafari/maps';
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
  trusted_keys: { name: string; fingerprint: string }[];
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
export type JobKind = 'install' | 'verify' | 'export';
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
  | { kind: 'install'; file: string }
  | { kind: 'verify'; dataset: string; version: string }
  | { kind: 'export'; dataset: string; version: string; files?: string[]; base?: string };

const at = (...parts: string[]) => parts.map(encodeURIComponent).join('/');

export const getStatus = (signal?: AbortSignal) => api<DataStatus>('/data/status', { signal });
export const getPackages = (signal?: AbortSignal) => api<PackageFile[]>('/data/packages', { signal });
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

export const isLive = (j: Job) => j.state === 'queued' || j.state === 'running';

/** What a file of a dataset gives to the map; the name of a `*-<source>.jgf` file also tells whose it is. */
export function partOf(name: string): { part: 'tiles' | 'features' | 'search' | 'routing' | 'terrain' | 'report' | 'other'; source?: string } {
  const layer = /^(extra|search)-([a-z0-9_-]+)\.jgf$/.exec(name);
  if (layer) return { part: layer[1] === 'extra' ? 'features' : 'search', source: layer[2] };
  const parts = { 'tiles.jgf': 'tiles', 'features.jgf': 'features', 'search.jgf': 'search', 'graph.jgf': 'routing', 'terrain.jgf': 'terrain', 'fusion.json': 'report' } as const;
  return { part: parts[name as keyof typeof parts] ?? 'other' };
}
