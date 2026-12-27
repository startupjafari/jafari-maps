/* A stand-in for the parts of the server that are hard to bring into a given state: a broken
 * package, an unknown key, a full disk, a connection lost half-way. It exists only in tests; the
 * same screens against a real server are in platform.spec.ts. */
import type { Page, Route } from '@playwright/test';

const GB = 1024 ** 3;
const source = (id: string, attribution: string, license: string) => ({ id, version: '261221', license, attribution, url: 'https://example.org/licence' });
const OSM = source('osm', '© OpenStreetMap contributors', 'ODbL-1.0');
const OVERTURE = source('overture', '© Overture Maps Foundation', 'ODbL-1.0');
const names = { kk: 'Қазақстан', ru: 'Казахстан', en: 'Kazakhstan' };
const files = [
  { name: 'tiles.jgf', bytes: 0.28 * GB },
  { name: 'features.jgf', bytes: 0.15 * GB },
  { name: 'search.jgf', bytes: 0.05 * GB },
  { name: 'graph.jgf', bytes: 0.76 * GB },
  { name: 'terrain.jgf', bytes: 0.4 * GB },
  { name: 'extra-geonames.jgf', bytes: 0.01 * GB },
  { name: 'fusion.json', bytes: 9000 },
];
const version = (v: string, created: string, current: boolean) => ({ id: 'kazakhstan', version: v, names, current, bytes: files.reduce((s, f) => s + f.bytes, 0), created, files, sources: [OSM, OVERTURE] });
const info = (v: string, o: object = {}) => ({
  id: v.padEnd(32, '0'), dataset: 'kazakhstan', version: v, names, created: '2027-01-05T00:00:00Z', bytes: 0.9 * GB, unpacked: 1.6 * GB,
  files, sources: [OSM, OVERTURE], needs: null, platform: '0.1.0', signer: '3f9a 11c0 77de 0b52', trusted_by: 'Jafari Maps', ...o,
});

type Json = Record<string, unknown>;
const NOW = Math.floor(Date.parse('2026-12-23T09:00:00Z') / 1000);
const at = (seconds: number) => new Date(seconds * 1000).toISOString();
const free = { id: 'CC0-1.0', attribution: 'U.S. Geological Survey', url: 'https://example.org/terms', store: true, redistribute: true, commercial: true };
/** What the server gives new data until it is told otherwise. */
const STAFF = { role: 'viewer', users: null };
/** A source as `GET /sources` tells it. */
export const fakeSource = (id: string, name: string, state: Json = {}, definition: Json = {}): Json => ({
  definition: {
    id, names: { ru: name, kk: `${id} (kk)`, en: `${id} (en)` }, about: { ru: 'Описание источника', kk: 'Дереккөз сипаттамасы', en: 'What the source is' }, readiness: 'ready', reason: {}, license: free, group: 'live', theme: 'earthquakes',
    color: '#ff6b6b', icon: 'activity', shape: 'point', kind: 'observation', request: { format: 'geojson', urls: ['https://example.org/data'] }, schedule: { every: '15m', fresh_for: '1h', at_least: '5m' }, bbox: [46, 40, 88, 56], ...definition,
  },
  builtin: true, enabled: true, every: 900, has_key: false, status: 'current', blocked: null, current: null, fresh_for: 3600, last_run: null, next_run: null, bytes_on_disk: 0, by_category: {}, access: null, ...state,
});
export const fakeRun = (id: number, o: Json = {}): Json => ({ id, state: 'done', cause: 'schedule', started: at(NOW - id * 900), finished: at(NOW - id * 900 + 2), bytes: 45_000, read: 130, dropped: {}, added: 3, changed: 1, removed: 2, version: 10 - id, error: null, ...o });
export const fakeVersion = (version: number, objects: number, current = false): Json => ({ version, created: at(NOW - 900), observed: at(NOW - 1200), fetched: at(NOW - (10 - version) * 900), objects, current });
export const SOURCES = () => [
  fakeSource('usgs-earthquakes', 'Землетрясения USGS', { current: fakeVersion(9, 124, true), last_run: fakeRun(1, { dropped: { duplicate: 4, outside: 2 } }), next_run: at(NOW + 600), bytes_on_disk: 180_000 }),
  fakeSource('air-sensors', 'Датчики воздуха', { status: 'stale', current: fakeVersion(4, 1310, true), last_run: fakeRun(1, { state: 'failed', error: 'http_503', dropped: { duplicate: 1 } }), next_run: at(NOW + 300), bytes_on_disk: 2_400_000 }, { theme: 'air', license: { ...free, id: 'LicenseRef-Closed', redistribute: false } }),
  fakeSource('own-gps', 'Служебный транспорт', { builtin: false, status: 'local', enabled: false, current: fakeVersion(2, 18, true), last_run: fakeRun(1), access: { role: 'editor', users: ['u2', 'u3'] } }, { internal: true, theme: 'own-gps' }),
  fakeSource('metar', 'Погода на аэродромах', { enabled: false, status: 'empty' }, { theme: 'weather' }),
  fakeSource('firms-fires', 'Пожары NASA FIRMS', { enabled: false, status: 'empty', blocked: 'needs_key' }, { readiness: 'needs_key', theme: 'fires', reason: { ru: 'Бесплатный ключ выдаёт NASA', kk: 'Тегін кілтті NASA береді', en: 'NASA issues a free key' } }),
  fakeSource('road-cameras', 'Камеры на трассах', { enabled: false, status: 'empty', blocked: 'needs_agreement' }, { readiness: 'needs_agreement', theme: 'cameras', reason: { ru: 'Владелец отдаёт кадры только по договору', kk: 'Иесі кадрларды тек келісімшартпен береді', en: 'The owner shares frames only under a contract' }, license: { ...free, store: false, redistribute: false, commercial: false } }),
];
interface Job extends Json { id: string; kind: string; target: string; state: string; done: number; total: number; error: string | null; created: string }

export class Fake {
  user: Json | null = { id: 'u1', login: 'owner', name: 'Владелец', role: 'owner', totp: false, origin: 'local' };
  mode = 'air-gapped';
  /** false: a server without --manage-data; it still tells its state. */
  manageable = true;
  free = 120 * GB;
  datasets = [version('261221', '2026-12-21T00:00:00Z', true), version('261101', '2026-11-01T00:00:00Z', false)];
  packages: Json[] = [];
  /** Files of pictures, `*.sqlite`. */
  pictures: Json[] = [];
  uploads: { id: string; file: string; bytes: number; offset: number }[] = [];
  jobs: Job[] = [];
  /** Called for each part; may break the connection. */
  onPut: (n: number) => 'cut' | 'lost' | 'ok' = () => 'ok';
  puts: number[] = [];
  sources: Json[] = SOURCES();
  runs: Json[] = [fakeRun(1, { dropped: { duplicate: 4, outside: 2 } }), fakeRun(2, { state: 'unchanged', added: 0, changed: 0, removed: 0 }), fakeRun(3, { state: 'failed', cause: 'manual', error: 'timeout', read: 0, added: 0, changed: 0, removed: 0 })];
  versions: Json[] = [fakeVersion(9, 124, true), fakeVersion(8, 123), fakeVersion(7, 119)];
  themes: Json[] = [];
  /** Answers of `POST /sources/test`, the last one stays. */
  reports: Json[] = [{ ok: true, error: null, millis: 412, bytes: 45_000, read: 130, dropped: {}, sample: [{ id: 'q1', geometry: { type: 'Point', coordinates: [76.9, 43.2] }, names: { ru: 'M 4.1' }, observed: at(NOW - 1200), props: { magnitude: 4.1 } }], fields: [], records: [] }];
  updates: Json = { configured: false };
  token: string | null = null;
  history: Json[] = [];
  trusted: Json[] = [{ name: 'Jafari Maps', fingerprint: '3f9a 11c0 77de 0b52' }];
  previews: Record<string, Json> = {};
  /** Requests that changed something, for the test to look at. */
  log: string[] = [];

  async install(page: Page) {
    await page.route('**/api/v1/auth/status', async (r) => {
      const real = await (await r.fetch()).json();
      return r.fulfill({ json: { ...real, setup_required: false, mode: this.mode, ldap: false } });
    });
    await page.route('**/api/v1/auth/me', (r) =>
      this.user ? r.fulfill({ json: { user: this.user, organization: { id: 'o1', name: 'Jafari' } } }) : this.#no(r, 401, 'unauthorized'),
    );
    await page.route(/\/api\/v1\/(sources|themes)([/?].*)?$/, (r) => this.#sources(r));
    for (const list of ['places', 'layers', 'users', 'keys', 'audit', 'briefs', 'drills', 'channels', 'arrivals', 'assistant/commands']) await page.route(new RegExp(`/api/v1/${list}(\\?.*)?$`), (r) => r.fulfill({ json: [] }));
    await page.route('**/api/v1/briefs/plan', (r) => r.fulfill({ json: null }));
    await page.route('**/api/v1/data/**', (r) => this.#data(r));
  }
  #no = (r: Route, status: number, code: string) => r.fulfill({ status, json: { error: { code, message: code } } });

  async #data(r: Route) {
    const req = r.request();
    const url = new URL(req.url());
    const path = url.pathname.replace(/^.*\/data\//, '').split('/').map(decodeURIComponent);
    const method = req.method();
    if (!this.manageable && path[0] !== 'status') return this.#no(r, 403, 'data_locked');
    if (method !== 'GET' && method !== 'PUT') this.log.push(`${method} ${path.join('/')} ${req.postData() ?? ''}`.trim());
    if (method === 'GET') {
      if (path[0] === 'status')
        return r.fulfill({ json: { mode: this.mode, manageable: this.manageable, disk: { total: 500 * GB, free: this.free }, datasets: this.datasets, trusted_keys: this.trusted } });
      if (path[0] === 'jobs') this.#work();
      if (path[2] === 'preview') return r.fulfill({ json: this.previews[path[1]!] ?? this.#preview(path[1]!) });
      return r.fulfill({ json: this[path[0] as 'jobs' | 'uploads' | 'packages' | 'pictures' | 'updates' | 'history'] });
    }
    if (path[0] === 'uploads') return this.#upload(r, method, path[1], Number(url.searchParams.get('offset')));
    if (path[0] === 'updates') {
      this.token = method === 'DELETE' ? null : (req.postDataJSON() as { token: string }).token;
      this.updates = { ...this.updates, token: !!this.token, error: null };
      return r.fulfill({ status: 204 });
    }
    if (path[0] === 'trust') {
      const b = req.postDataJSON() as { key?: string; name?: string; password?: string; dry_run?: boolean };
      const key = { name: b.key?.split(' ')[1] ?? b.name, fingerprint: 'aa11 bb22 cc33 dd44' };
      if (b.dry_run) return b.key?.startsWith('jmaps') ? r.fulfill({ json: key }) : this.#no(r, 400, 'bad_key');
      if (b.password !== 'correct horse battery') return this.#no(r, 400, 'wrong_password');
      this.trusted = method === 'DELETE' ? this.trusted.filter((k) => k.fingerprint !== path[1]) : [...this.trusted, key];
      return method === 'DELETE' ? r.fulfill({ status: 204 }) : r.fulfill({ status: 201, json: key });
    }
    if (path[0] === 'packages') {
      this.packages = this.packages.filter((p) => p.file !== path[1]);
      this.pictures = this.pictures.filter((p) => p.file !== path[1]);
      return r.fulfill({ status: 204 });
    }
    if (path[0] === 'datasets') {
      const v = this.datasets.find((d) => d.version === path[2])!;
      if (method === 'DELETE') {
        if (v.current) return this.#no(r, 409, 'dataset_active');
        this.datasets = this.datasets.filter((d) => d !== v);
      } else this.datasets = this.datasets.map((d) => ({ ...d, current: d === v }));
      return r.fulfill({ status: 204 });
    }
    if (path[1]) {
      const job = this.jobs.find((j) => j.id === path[1])!;
      job.state = { pause: 'paused', resume: 'running', cancel: 'cancelled' }[path[2]!]!;
      return r.fulfill({ json: job });
    }
    const b = req.postDataJSON() as Json;
    const job: Job = { id: `j${this.jobs.length}`, kind: String(b.kind), target: b.file || b.package ? String(b.file ?? b.package) : `${b.dataset}/${b.version}`, state: 'running', done: 0, total: 100, error: null, created: new Date().toISOString() };
    this.jobs.push(job);
    return r.fulfill({ status: 202, json: job });
  }

  /** Every look at the list moves the running job. */
  step = 20;
  #work() {
    const job = this.jobs.find((j) => j.state === 'running');
    if (!job) return;
    job.done = Math.min(100, job.done + this.step);
    if (job.done < 100) return;
    job.state = 'done';
    const p = this.packages.find((x) => x.file === job.target);
    if (job.kind === 'download') {
      this.addPackage(job.target);
      this.updates = { ...this.updates, packages: (this.updates.packages as Json[]).map((x) => (x.file === job.target ? { ...x, state: 'downloaded' } : x)) };
    }
    if (job.kind === 'install' && p && (p.info as Json).kind !== 'layers') this.datasets = [version(String((p.info as Json).version), '2027-01-05T00:00:00Z', false), ...this.datasets];
  }

  async #upload(r: Route, method: string, id: string | undefined, offset: number) {
    if (method === 'POST') {
      const b = r.request().postDataJSON() as { file: string; bytes: number };
      const u = { id: `up${this.uploads.length + 1}`, ...b, offset: 0 };
      this.uploads.push(u);
      return r.fulfill({ status: 201, json: u });
    }
    const u = this.uploads.find((x) => x.id === id);
    if (!u) return this.#no(r, 404, 'not_found');
    if (method === 'DELETE') {
      this.uploads = this.uploads.filter((x) => x !== u);
      return r.fulfill({ status: 204 });
    }
    this.puts.push(offset);
    const what = this.onPut(this.puts.length);
    if (what === 'cut') return r.abort('connectionreset');
    if (offset !== u.offset) return this.#no(r, 409, 'bad_offset');
    // Chromium does not show the test the body of a Blob; the size follows from the offset.
    u.offset = Math.min(u.bytes, offset + 4 * 1024 * 1024);
    if (u.offset === u.bytes) {
      this.uploads = this.uploads.filter((x) => x !== u);
      this.packages.push({ file: u.file, bytes: u.bytes, info: info('270105'), error: null });
    }
    return what === 'lost' ? r.abort('connectionreset') : r.fulfill({ json: { offset: u.offset } });
  }

  #preview(file: string): Json {
    const i = this.packages.find((p) => p.file === file)!.info as Json;
    return { info: i, installable: true, error: null, older: false, disk: { need: 1.6 * GB, free: this.free }, layers: [], map: { installed: this.datasets.find((d) => d.current)?.version ?? null, incoming: i.version, older: false } };
  }

  /** `/sources` and `/themes`: what the server would keep, without the engine behind it. */
  async #sources(r: Route) {
    const req = r.request();
    const url = new URL(req.url());
    const [kind, id, what] = url.pathname.replace(/^.*\/api\/v1\//, '').split('/').map(decodeURIComponent);
    const method = req.method();
    const json = () => (req.postData() ? (req.postDataJSON() as Json) : {});
    if (method !== 'GET') {
      const file = what === undefined && id === 'import';
      this.log.push(`${method} ${[kind, id, what].filter(Boolean).join('/')}${file ? url.search : req.postData() ? ` ${req.postData()}` : ''}`);
      if (!this.manageable) return this.#no(r, 403, 'data_locked');
    }
    if (kind === 'themes') {
      if (method === 'GET') return r.fulfill({ json: this.themes });
      if (method === 'DELETE') {
        this.themes = this.themes.filter((x) => x.id !== id);
        return r.fulfill({ status: 204 });
      }
      const made = { ...json(), id: id ?? `theme-${this.themes.length + 1}` };
      this.themes = [...this.themes.filter((x) => x.id !== made.id), made];
      return r.fulfill({ status: id ? 200 : 201, json: made });
    }
    if (!id) {
      if (method === 'GET') return r.fulfill({ json: this.sources });
      const d = json().definition as Json;
      if (/[?&](api_?key|token)=[^{]/.test(JSON.stringify(d))) return this.#no(r, 400, 'secret_in_source');
      const made = { ...fakeSource(String(d.id), '', { builtin: false, enabled: false, status: 'empty', access: STAFF }), definition: d };
      this.sources = [...this.sources, made];
      return r.fulfill({ status: 201, json: made });
    }
    if (id === 'test' && /[?&](api_?key|token)=[^{]/.test(req.postData() ?? '')) return this.#no(r, 400, 'secret_in_source');
    if (id === 'test') return r.fulfill({ json: this.reports.length > 1 ? this.reports.shift() : this.reports[0] });
    if (id === 'import') {
      const made = fakeSource('from-file', url.searchParams.get('name')!, { builtin: false, status: 'local', current: fakeVersion(1, 3, true), access: STAFF }, { request: null });
      this.sources = [...this.sources, made];
      return r.fulfill({ status: 201, json: made });
    }
    const s = this.sources.find((x) => (x.definition as Json).id === id);
    if (!s) return this.#no(r, 404, 'not_found');
    if (what === 'runs') return r.fulfill({ json: this.runs });
    if (what === 'versions') return r.fulfill({ json: this.versions });
    if (what === 'key') s.has_key = method === 'PUT';
    if (what === 'key') s.blocked = s.has_key ? null : 'needs_key';
    if (what === 'sync') s.last_run = fakeRun(0, { state: 'running', finished: null, cause: 'manual' });
    if (what === 'cancel') s.last_run = fakeRun(0, { state: 'cancelled', cause: 'manual' });
    if (what === 'rollback') this.versions = this.versions.map((v) => ({ ...v, current: v.version === json().version }));
    if (what) return r.fulfill({ status: what === 'key' ? 204 : 202, json: what === 'key' ? undefined : {} });
    if (method === 'DELETE') {
      this.sources = this.sources.filter((x) => x !== s);
      return r.fulfill({ status: 204 });
    }
    Object.assign(s, json());
    return r.fulfill({ json: s });
  }

  addPackage(file: string, o: { error?: string; info?: object; version?: string } = {}) {
    this.packages.push({ file, bytes: 0.9 * GB, info: o.error ? null : info(o.version ?? '270105', o.info), error: o.error ?? null });
  }
}
