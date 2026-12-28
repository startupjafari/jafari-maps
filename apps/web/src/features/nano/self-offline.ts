import type { Bounds, DatasetInfo, LngLat } from '@jafari/maps';
import { selfDict } from '../../i18n/nano-self';
import { nearestSettlement } from '../../lib/api';
import { datasets } from '../../lib/data';
import { load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import OfflineView from './OfflineView';
import type { Doing } from './turns';

/*
 * An area of the map in the browser: `public/sw.js` answers with it when the server does not. The worker is registered with the first
 * area and gone with the last one, so nobody else ever has it.
 */

export interface Area {
  id: string;
  name: string;
  centre: LngLat;
  /** From the middle to each side, km. */
  reach: number;
  bytes: number;
  relief: boolean;
  /** Of the data that were taken. */
  version: string;
  at: number;
}
export const REACHES = [5, 15, 40] as const;
const AREA = 'jm-offline-area-';
const DATA = 'jm-offline-data';
const isAreas = (v: unknown): v is Area[] => Array.isArray(v) && v.every((a) => typeof a?.id === 'string' && Array.isArray(a.centre) && typeof a.bytes === 'number');
interface Offline {
  areas: readonly Area[];
  /** Bytes of the program itself, once it is kept. */
  shell: number;
  /** 0..1 while an area is being downloaded. */
  done: number | null;
}
export const offline = createStore<Offline>({ areas: load('offline-areas', isAreas, []), shell: load('offline-shell', (v): v is number => typeof v === 'number', 0), done: null });
export const useOffline = <R>(select: (s: Offline) => R) => useStore(offline, select);
/** Both are only for a page that came over HTTPS or from this very computer. */
export const canKeep = () => typeof caches !== 'undefined' && typeof navigator !== 'undefined' && 'serviceWorker' in navigator;

export const boxOf = ([lon, lat]: LngLat, km: number): Bounds => {
  const dy = km / 111.32;
  const dx = dy / Math.max(0.05, Math.cos((lat * Math.PI) / 180));
  return [lon - dx, Math.max(-85, lat - dy), lon + dx, Math.min(85, lat + dy)];
};
const column = (lon: number, z: number) => Math.floor(((lon + 180) / 360) * 2 ** z);
const row = (lat: number, z: number) => Math.floor(((1 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / Math.PI) / 2) * 2 ** z);
/** Tiles of a box, by zoom: the whole planet of the first levels is there anyway. */
export function tilesOf([w, s, e, n]: Bounds, deepest: number): [number, number, number][] {
  const out: [number, number, number][] = [];
  for (let z = 0; z <= deepest; z++) {
    const size = 2 ** z;
    // The whole view of a screen at this zoom is wider than a small box: one more tile on each side while they are few.
    const more = z < 12 ? 1 : 0;
    const top = Math.max(0, row(n, z) - more);
    const bottom = Math.min(size - 1, row(s, z) + more);
    const seen = new Set<number>();
    for (let c = column(w, z) - more; c <= column(e, z) + more; c++) {
      const x = ((c % size) + size) % size;
      if (seen.has(x)) continue;
      seen.add(x);
      for (let y = top; y <= bottom; y++) out.push([z, x, y]);
    }
  }
  return out;
}
export function urlsOf(d: DatasetInfo, box: Bounds, relief: boolean): string[] {
  const data = `${encodeURIComponent(d.id)}/${encodeURIComponent(d.version)}`;
  const urls = tilesOf(box, d.max_zoom).map((t) => `/api/v1/tiles/${data}/${t.join('/')}`);
  if (relief && d.terrain) urls.push(...tilesOf(box, d.terrain.max_zoom).map((t) => `/api/v1/terrain/${data}/${t.join('/')}`));
  return urls;
}

const zoomIn = (url: string) => `${url.split('/')[3]} ${url.split('/').at(-3)}`;
/** Bytes, by a few tiles of every level: they lie in the cache of the browser then, and are not asked for twice. */
export async function weigh(urls: readonly string[], signal: AbortSignal): Promise<number> {
  const levels = new Map<string, string[]>();
  for (const u of urls) levels.set(zoomIn(u), [...(levels.get(zoomIn(u)) ?? []), u]);
  let sum = 0;
  for (const list of levels.values()) {
    const most = Math.min(list.length, 6);
    const some = Array.from({ length: most }, (_, i) => list[Math.floor(((i + 0.5) * list.length) / most)]!);
    const sizes = await Promise.all(some.map(async (u) => (await sizeOf(await fetch(u, { signal })))));
    sum += (sizes.reduce((a, b) => a + b, 0) / most) * list.length;
  }
  return sum;
}
async function sizeOf(r: Response) {
  if (r.status === 204 || r.status === 404) return 0;
  if (!r.ok) throw new Error(`${r.status}`);
  return (await r.arrayBuffer()).byteLength;
}
export async function shellSize(signal: AbortSignal): Promise<number> {
  const r = await fetch('/offline.json', { cache: 'no-store', signal });
  if (!r.ok) throw new Error(`${r.status}`);
  return ((await r.json()) as { files: { size: number }[] }).files.reduce((s, f) => s + f.size, 0);
}

/** The program is kept by the worker, in the same way as it is renewed by it. */
async function keepShell(signal: AbortSignal) {
  await navigator.serviceWorker.register('/sw.js');
  const { active } = await navigator.serviceWorker.ready;
  await new Promise<void>((resolve, reject) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = ({ data }) => (data === true ? resolve() : reject(new Error(String(data))));
    signal.addEventListener('abort', () => reject(signal.reason), { once: true });
    active!.postMessage('renew', [port2]);
  });
}
/** What the program asks for first. Nothing of who is signed in is kept. */
async function keepStart() {
  const data = await caches.open(DATA);
  const origin = location.origin;
  for (const path of ['/api/v1/datasets', '/api/v1/world']) {
    const r = await fetch(path, { cache: 'no-store' });
    if (r.ok) await data.put(origin + path, r);
    else await data.delete(origin + path);
  }
  const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
  const status = (await (await fetch('/api/v1/auth/status', { cache: 'no-store' })).json()) as object;
  // The map that is here already is opened to who has this browser.
  await data.put(`${origin}/api/v1/auth/status`, json({ ...status, setup_required: false, public_access: true, offline: true }));
  await data.put(`${origin}/api/v1/auth/me`, json({ error: { code: 'unauthorized', message: 'kept copy' } }, 401));
}
export async function download(area: Omit<Area, 'bytes' | 'id' | 'at' | 'version'>, d: DatasetInfo, signal: AbortSignal) {
  const id = Date.now().toString(36);
  const urls = urlsOf(d, boxOf(area.centre, area.reach), area.relief);
  offline.set({ done: 0 });
  let bytes = 0;
  let at = 0;
  try {
    // Asked for at a press: without it the browser may throw the area away when the disk is full.
    await navigator.storage?.persist?.().catch(() => false);
    await keepShell(signal);
    await keepStart();
    const cache = await caches.open(AREA + id);
    const next = async () => {
      while (at < urls.length) {
        const url = urls[at++]!;
        signal.throwIfAborted();
        const r = await take(url, signal);
        const body = await r.clone().arrayBuffer();
        bytes += body.byteLength;
        // "Nothing there" is an answer as well: without it the map would ask again and again.
        await cache.put(location.origin + url, r);
        if (at % 8 === 0) offline.set({ done: at / urls.length });
      }
    };
    await Promise.all(Array.from({ length: 6 }, next));
    const shell = await shellSize(signal);
    const areas = [...offline.get().areas, { ...area, id, bytes, version: d.version, at: Date.now() }];
    if (!save('offline-areas', areas)) throw new Error('storage');
    save('offline-shell', shell);
    offline.set({ areas, shell });
  } catch (e) {
    await caches.delete(AREA + id);
    if (!offline.get().areas.length) await dropAll();
    throw e;
  } finally {
    offline.set({ done: null });
  }
}
async function take(url: string, signal: AbortSignal): Promise<Response> {
  for (let i = 0; ; i++) {
    const r = await fetch(url, { signal });
    if (r.ok || r.status === 404) return r.status === 404 ? new Response(null, { status: 204 }) : r;
    if (r.status !== 429 || i > 8) throw new Error(`${url}: ${r.status}`);
    await new Promise((f) => setTimeout(f, 1000 * Math.max(1, Number(r.headers.get('retry-after')) || i + 1)));
  }
}
export async function dropArea(id: string) {
  await caches.delete(AREA + id);
  const areas = offline.get().areas.filter((a) => a.id !== id);
  save('offline-areas', areas);
  offline.set({ areas });
  if (!areas.length) await dropAll();
}
/** Nothing of ours stays in the browser. */
async function dropAll() {
  for (const name of await caches.keys()) if (name.startsWith('jm-offline-')) await caches.delete(name);
  const worker = await navigator.serviceWorker.getRegistration('/');
  await worker?.unregister();
  save('offline-areas', []);
  save('offline-shell', 0);
  offline.set({ areas: [], shell: 0 });
}
/** The browser may have thrown some away. */
export async function check() {
  if (!canKeep()) return;
  const there = new Set(await caches.keys());
  const { areas } = offline.get();
  const left = areas.filter((a) => there.has(AREA + a.id));
  if (left.length === areas.length) return;
  save('offline-areas', left);
  offline.set({ areas: left });
  if (!left.length) await dropAll();
}
export async function nameOfArea(centre: LngLat, lang: Parameters<typeof nearestSettlement>[1], signal: AbortSignal): Promise<string> {
  const d = datasets.get().current;
  const near = d && (await nearestSettlement(centre, lang, d.id, signal).catch(() => null));
  return near?.name ?? `${centre[1].toFixed(2)}, ${centre[0].toFixed(2)}`;
}

export function answerOffline(d: Doing) {
  const say = selfDict[d.lang];
  d.answer({ title: say.offline, text: canKeep() ? say.offlineText : say.offlineInsecure, ...(canKeep() && { view: OfflineView }) });
}
