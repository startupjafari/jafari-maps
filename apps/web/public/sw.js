/*
 * Works only for who has downloaded an area of the map: registered by self-offline.ts, and gone with the last area.
 *
 * It must never hold back a new version of the program: the page is always asked of the server first, and what is kept is only for a
 * failed connection. A new version is kept as a whole or not at all, and the old one is deleted then.
 */
const SHELL = 'jm-offline-shell';
const DATA = 'jm-offline-data';
const AREA = 'jm-offline-area-';

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

const down = (r) => r.status === 502 || r.status === 503 || r.status === 504;
async function kept(name, key) {
  return (await caches.has(name)) ? (await caches.open(name)).match(key) : undefined;
}

let renewing = null;
/** Brings what is kept of the program to the version of the server. */
const renew = () => (renewing ??= bring().finally(() => (renewing = null)));
async function bring() {
  const list = await fetch('/offline.json', { cache: 'no-store' });
  if (!list.ok) throw new Error(`offline.json: ${list.status}`);
  const { id, files } = await list.clone().json();
  const shell = await caches.open(SHELL);
  const old = await shell.match('/offline.json');
  if (old && (await old.json()).id === id) return;
  const page = await fetch('/', { cache: 'no-store' });
  if (!page.ok) throw new Error(`/: ${page.status}`);
  const wanted = files.map((f) => f.url);
  for (let i = 0; i < wanted.length; i += 8)
    await Promise.all(
      wanted.slice(i, i + 8).map(async (url) => {
        // The names of these change with what is in them.
        if (url.startsWith('/assets/') && (await shell.match(url))) return;
        const r = await fetch(url);
        if (!r.ok) throw new Error(`${url}: ${r.status}`);
        await shell.put(url, r);
      }),
    );
  // The page comes last: until then the old one with its own files is whole.
  await shell.put('/', page);
  await shell.put('/offline.json', list);
  const now = new Set([...wanted, '/', '/offline.json']);
  for (const r of await shell.keys()) if (!now.has(new URL(r.url).pathname)) await shell.delete(r);
}

self.addEventListener('message', (e) => {
  if (e.data === 'renew') e.waitUntil(renew().then(() => e.ports[0]?.postMessage(true), (x) => e.ports[0]?.postMessage(String(x))));
});

async function open(e) {
  try {
    const r = await fetch(e.request);
    if (!down(r)) {
      // Not awaited: the page does not wait for its copy.
      if (r.ok) e.waitUntil(renew().catch(() => {}));
      return r;
    }
    return (await kept(SHELL, '/')) ?? r;
  } catch (x) {
    const page = await kept(SHELL, '/');
    if (page) return page;
    throw x;
  }
}
async function serverFirst(request, name) {
  try {
    const r = await fetch(request);
    return down(r) ? ((await kept(name, request.url)) ?? r) : r;
  } catch (x) {
    const r = await kept(name, request.url);
    if (r) return r;
    throw x;
  }
}
async function tile(request) {
  // The address names the version of the data: what is kept under it can not be old.
  for (const name of await caches.keys()) {
    const r = name.startsWith(AREA) && (await kept(name, request.url));
    if (r) return r;
  }
  return fetch(request);
}

const STARTS = new Set(['/api/v1/auth/status', '/api/v1/auth/me', '/api/v1/datasets', '/api/v1/world']);
self.addEventListener('fetch', (e) => {
  const { request } = e;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== self.location.origin) return;
  const { pathname } = url;
  if (request.mode === 'navigate') return void (pathname === '/' && e.respondWith(open(e)));
  if (/^\/api\/v1\/(tiles|terrain)\//.test(pathname)) return e.respondWith(tile(request));
  // `no-store`: the page asks whether the server is there, lib/media.ts.
  if (STARTS.has(pathname) && request.cache !== 'no-store') return e.respondWith(serverFirst(request, DATA));
  if (pathname.startsWith('/assets/')) return e.respondWith(kept(SHELL, pathname).then((r) => r ?? fetch(request)));
  if (/^\/[\w-]+\.(js|svg|webmanifest)$/.test(pathname) && pathname !== '/sw.js') e.respondWith(serverFirst(request, SHELL));
});
