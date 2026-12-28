import { Ambience, LEVEL, moment, pace } from './atmosphere.js';
import { BodySky, Flyover, type Led, flatPath } from './bodysky.js';
import { finite, full } from './checks.js';
import { type Buildings, checkSelected, flattenColors, pushBuildings } from './buildings.js';
import { type Backend, type Engine, choose, createEngine, standIn } from './engine.js';
import { type FlatFlyers, flatAircraft, flatSatellites, flatShips, KINDS, kindOf, pushFlyers } from './flyers.js';
import { Gestures } from './gestures.js';
import { PICTURE, TileLoader, WorkerPool } from './loader.js';
import { checkClasses } from './names.js';
import { Company } from './neighbour.js';
import { type FlatOverlay, flatten } from './overlay.js';
import { type Thematic, checkThematic, isThematic, pushThematic } from './thematic.js';
import { type FlatMoment, checkMoment, pushMoment } from './moments.js';
import { type Wind, checkWind, pushWind } from './wind.js';
import { type FlatPicture, PictureLoader, checkPicture, sameTiles } from './picture.js';
import { Crossing } from './passage.js';
import { type FlatPalette, flattenPalettes } from './palette.js';
import { type FlatLayer, checkLayer, frameQuery, heightZooms, pushBody, pushHeights, radiusOf, sameFiles, worldOf } from './planet.js';
import { type PlayOptions, Player, type Stage, checkShots } from './play.js';
import { QUALITY_OF, Sharpness } from './quality.js';
import { type StyleSheet, sheetOf } from './styles.js';
import type {
  AircraftFix, Atmosphere, BodyInSky, Bounds, BuildingColors, Camera, FlyerPlace, FlyerRef, ImageOverlay, JafariMap, Language, LayerGroup, LngLat, MapEvents, MapOptions, MapStats, MapStyle, Marker, MarkerOptions, Neighbour, NeighbourSpot,
  Overlay, OverlayHit, Padding, Palette, Passage, PickedFeature, PlanetLayer, Playback, Profile, Projection, Quality, Recording, Relief, SatelliteOrbit, ShipFix, Shot, SunVector, Theme, TravelOptions, Waypoint, WindField, WorldId,
} from './types.js';

/** A moving map gives so much of every frame to new tiles, ms, and at least one tile. */
const UPLOAD = 3;
/** A map that waits behind another one that moves draws once in so many ms. */
const CALM = 120;
/** Half of the side of the picture of a globe, in its radii; the engine knows the same number. */
const MARGIN = 1.02;

const LABEL: Record<Language, string> = { kk: 'Карта', ru: 'Карта', en: 'Map' };
const GROUPS: readonly LayerGroup[] = ['poi', 'buildings', 'labels', 'transit', 'landcover'];

type Point = [number, number];
type Handlers = { [E in keyof MapEvents]: Set<(v: MapEvents[E]) => void> };

/** Everything needed to build the engine again after the GPU was lost. */
interface Look {
  theme: Theme;
  /** Of `setStyle`; `null` after `setTheme`. */
  style: StyleSheet | null;
  language: Language;
  hidden: Set<LayerGroup>;
  opacity: Map<LayerGroup, number>;
  palettes: Record<Theme, FlatPalette>;
  buildings3d: boolean;
  buildings: Buildings;
  disputedDashed: boolean;
  projection: Projection;
  relief: Relief;
  padding: Required<Padding>;
  overlays: Map<string, FlatOverlay>;
  overlayOpacity: Map<string, number>;
  thematic: Map<string, Thematic>;
  /** Of overlays of events. */
  moments: Map<string, FlatMoment>;
  wind: Wind | null;
  flyers: FlatFlyers;
  classes: Map<string, number>;
  pictures: Map<string, FlatPicture>;
  /** Of another body. */
  layers: Map<string, FlatLayer>;
  quality: Quality;
  spin: number;
  /** Where the divider stands. */
  compare: number | null;
}

export async function createMap(options: MapOptions): Promise<JafariMap> {
  const map = new WebMap(options);
  try {
    await map.start();
  } catch (e) {
    map.destroy();
    throw e;
  }
  return map;
}

function qualityOf(p: Profile) {
  if (!Object.hasOwn(QUALITY_OF, p)) throw new TypeError(`Unknown profile: ${String(p)}`);
  return QUALITY_OF[p];
}

function share(v: number): number {
  if (!Number.isFinite(v)) throw new TypeError('An opacity is a number from 0 to 1');
  return Math.min(Math.max(v, 0), 1);
}

class WebMap implements JafariMap {
  private readonly box: HTMLDivElement;
  private canvas = document.createElement('canvas');
  private creditLine: HTMLElement | null = null;
  private readonly markers = new Set<DomMarker>();
  private readonly markerLayer = document.createElement('div');
  private readonly handlers: Handlers = {
    load: new Set(), idle: new Set(), move: new Set(), moveend: new Set(), click: new Set(), dblclick: new Set(), contextmenu: new Set(),
    hover: new Set(), bodyhover: new Set(), neighbour: new Set(), error: new Set(),
  };
  private readonly look: Look;
  private readonly sharpness: Sharpness;
  private resting: ReturnType<typeof setTimeout> | undefined;
  private engine!: Engine;
  private backend: Backend = 'webgl2';
  private loader!: TileLoader;
  private pool!: WorkerPool;
  private readonly pictures = new Map<string, PictureLoader>();
  private readonly ambience: Ambience;
  private gestures: Gestures | null = null;
  private readonly bodySky: BodySky;
  private readonly company: Company;
  private bodyHovered: WorldId | null = null;
  private show: Led | null = null;
  /** On the way to another map: nobody hears of this one. */
  private away = false;
  /** On the way here from another map: it draws seldom, and what it has to do first is told by its first frame. */
  private calm = false;
  /** Waits for the next whole picture of the globe. */
  private sitter: ((picture: OffscreenCanvas | null) => void) | null = null;
  private readonly off = new AbortController();
  private observer: ResizeObserver | null = null;
  private size = { width: 1, height: 1, ratio: 1 };
  /** While somebody films the map: its size and its clock. */
  private film: { width: number; height: number; ratio: number; now: number } | null = null;

  private raf = 0;
  /** Tiles that the engine does not have yet. */
  private readonly arrived: [number, number, number, Uint8Array, Uint8Array][] = [];
  private dead = false;
  private broken = false;
  private recovering = false;
  private losses: number[] = [];
  private last: Camera;
  private moving = false;
  private announced = false;
  private wasIdle = false;
  private readonly frames: number[] = [];
  private drawn = 0;
  /** A frame was due while the GPU was at work on earlier ones. */
  private behind = false;
  private readonly costs: number[] = [];

  private flyersTimer: ReturnType<typeof setInterval> | undefined;

  private hoverAt: Point | null = null;
  private hoverTimer: ReturnType<typeof setTimeout> | undefined;
  private hovered: PickedFeature | null = null;
  private reduced: boolean;

  constructor(private readonly o: MapOptions) {
    const [w, s, e, n] = o.dataset.bbox;
    finite(w, s, e, n);
    this.last = {
      center: o.center ?? [(w + e) / 2, (s + n) / 2],
      zoom: o.zoom ?? 4,
      bearing: o.bearing ?? 0,
      pitch: o.pitch ?? 0,
    };
    finite(...this.last.center, this.last.zoom, this.last.bearing, this.last.pitch);
    const style = o.style === undefined ? null : sheetOf(o.style);
    this.look = {
      theme: style?.theme ?? o.theme ?? 'dark',
      style,
      language: o.language ?? 'ru',
      hidden: new Set(),
      opacity: new Map(),
      palettes: flattenPalettes(o.palette),
      buildings3d: true,
      buildings: { selected: [], colors: null },
      disputedDashed: false,
      projection: 'mercator',
      relief: { shading: false, contours: false, surface: false, exaggeration: 1, slopes: false },
      padding: full(0),
      overlays: new Map(),
      overlayOpacity: new Map(),
      thematic: new Map(),
      moments: new Map(),
      wind: null,
      flyers: { satellites: null, aircraft: null, ships: null, chosen: null },
      classes: new Map(),
      pictures: new Map(),
      layers: new Map(),
      quality: 'auto',
      spin: 0,
      compare: null,
    };
    if (o.profile !== undefined && o.quality !== undefined) throw new TypeError('Give either a profile or a quality');
    const quality = o.profile === undefined ? (o.quality ?? 'auto') : qualityOf(o.profile);
    if (!['auto', 'high', 'low'].includes(quality)) throw new TypeError(`Unknown quality: ${quality}`);
    this.look.quality = quality;
    this.sharpness = new Sharpness(quality, { ratio: devicePixelRatio, memory: (navigator as { deviceMemory?: number }).deviceMemory });
    const media = matchMedia('(prefers-reduced-motion: reduce)');
    this.reduced = o.reducedMotion ?? media.matches;
    if (o.reducedMotion === undefined) {
      media.addEventListener('change', () => this.set((g) => g.set_reduced_motion((this.reduced = media.matches))), { signal: this.off.signal });
    }

    this.box = document.createElement('div');
    this.box.style.cssText = 'position:absolute;inset:0;overflow:hidden;touch-action:none;user-select:none;-webkit-user-select:none;outline-offset:-2px;cursor:grab';
    this.markerLayer.style.cssText = 'position:absolute;inset:0;pointer-events:none;overflow:clip';
    if (o.interactive !== false) this.box.tabIndex = 0;
    else this.box.style.cssText += ';cursor:default;touch-action:auto';
    this.box.setAttribute('role', 'region');
    this.box.setAttribute('aria-label', LABEL[this.look.language]);
    if (getComputedStyle(o.container).position === 'static') o.container.style.position = 'relative';
    this.box.append(this.markerLayer);
    if (o.attribution !== false && o.dataset.attribution?.length) {
      this.creditLine = this.credits();
      this.tint();
      this.box.append(this.creditLine);
    }
    o.container.append(this.box);
    this.bodySky = new BodySky(o.dataset.body?.id ?? '');
    this.company = new Company(worldOf(o.dataset), {
      engine: () => (this.dead || this.recovering ? null : (this.engine ?? null)),
      wake: () => this.engine && this.wake(),
      decode: async (file) => (await this.pool.prepare(PICTURE, file, -1, 0)).prepared,
      changed: (s) => this.emit('neighbour', s),
    });
    this.ambience = new Ambience(this.box, { engine: () => (this.dead || this.recovering ? null : (this.engine ?? null)), wake: () => this.engine && this.wake() });
  }

  // ------------------------------------------------------------ start --

  async start(): Promise<void> {
    this.measure();
    // They load while the engine does.
    const deepest = heightZooms(this.o.dataset);
    this.pool = new WorkerPool(deepest, radiusOf(this.o.dataset));
    let failure: unknown;
    for (const backend of await choose(this.o.backend)) {
      try {
        this.engine = await this.build(backend);
        this.backend = backend;
        failure = undefined;
        break;
      } catch (e) {
        failure = e;
      }
    }
    if (failure !== undefined) {
      this.pool.close();
      throw new Error(`Jafari Maps needs WebGPU or WebGL 2: ${failure instanceof Error ? failure.message : String(failure)}`, { cause: failure });
    }
    if (this.dead) {
      this.pool.close();
      return this.engine.free();
    }
    this.last = this.camera();
    const { baseUrl, dataset, apiKey } = this.o;
    const api = `${baseUrl.replace(/\/+$/, '')}/api/v1`;
    const data = `${encodeURIComponent(dataset.id)}/${encodeURIComponent(dataset.version)}`;
    this.loader = new TileLoader(
      (zoom, x, y) => {
        const z = zoom & 31;
        const frame = frameQuery(zoom);
        if (!((zoom >> 5) & 3)) return `${api}/tiles/${data}/${z}/${x}/${y}${frame}`;
        // Contour lines are made from the terrain tile that contains them; the second request is for the HTTP cache.
        const up = Math.max(z - deepest[zoom >> 7]!, 0);
        return `${api}/terrain/${data}/${z - up}/${x >> up}/${y >> up}${frame}`;
      },
      apiKey ? { Authorization: `Bearer ${apiKey}` } : {},
      this.pool,
      {
        ready: (z, x, y, prepared, blob) => {
          this.arrived.push([z, x, y, prepared, blob]);
          // Under a moving map every frame takes a few of them.
          if (this.moving && !this.film) return this.wake();
          this.receive(Infinity);
          this.wake();
        },
        empty: (z, x, y) => (this.engine.tile_empty(z, x, y), this.wake()),
        broken: (z, x, y) => (this.engine.tile_broken(z, x, y), this.wake()),
        error: (e) => this.emit('error', e),
      },
    );
    addEventListener('online', () => {
      this.loader.retryNow();
      for (const p of this.pictures.values()) p.retryNow();
    }, { signal: this.off.signal });
    this.observer = new ResizeObserver(() => this.resize());
    this.observer.observe(this.o.container);
    this.watchRatio();
    if (this.o.interactive !== false) {
      this.gestures = new Gestures(this.box, {
        engine: () => this.engine,
        wake: () => this.wake(),
        pivot: () => this.pivot(),
        reducedMotion: () => this.reduced,
        tap: (kind, at, e, touch) => {
          const body = this.company.hit(at, touch);
          const features = body ? [] : this.queryFeatures(at, touch ? 12 : 4);
          this.emit(kind, { lngLat: this.unproject(at), point: at, features, ...(body && { body }), originalEvent: e });
        },
        hover: (at) => this.hoverMoved(at),
        moveEnd: () => this.wake(),
      });
    }
    this.wake();
  }

  /** A new canvas and engine with the current look. */
  private async build(backend: Backend): Promise<Engine> {
    const canvas = document.createElement('canvas');
    canvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block';
    canvas.setAttribute('aria-hidden', 'true');
    canvas.addEventListener('webglcontextlost', (e) => {
      e.preventDefault();
      if (canvas === this.canvas) this.lost('WebGL context lost');
    });
    this.canvas.remove();
    this.canvas = canvas;
    this.box.prepend(canvas);
    const engine = await createEngine(backend, canvas, this.size, this.o.dataset, (message) => {
      if (canvas === this.canvas) this.lost(message);
    }, this.sharpness.samples);
    pushBody(engine, this.o.dataset);
    engine.set_budget(this.sharpness.budget);
    const l = this.look;
    engine.set_reduced_motion(this.reduced);
    engine.set_theme(l.theme === 'light');
    engine.set_language(l.language);
    for (const g of l.hidden) engine.set_visible(g, false);
    for (const [g, v] of l.opacity) engine.set_opacity(g, v);
    this.pushPalettes(engine);
    engine.set_buildings_3d(l.buildings3d);
    pushBuildings(engine, l.buildings);
    engine.set_disputed_dashed(l.disputedDashed);
    engine.set_globe(l.projection === 'globe');
    const t = this.o.dataset.terrain;
    if (t) {
      engine.set_terrain(Float64Array.from(t.bbox), heightZooms(this.o.dataset)[0]!);
      pushHeights(engine, this.o.dataset);
      this.pushRelief(engine);
    }
    engine.set_padding(l.padding.top, l.padding.right, l.padding.bottom, l.padding.left);
    if (this.recovering) {
      const [lng, lat, zoom, bearing, pitch] = this.engine.camera() as unknown as [number, number, number, number, number];
      engine.jump(lng, lat, zoom, bearing, pitch);
    } else {
      const c = this.last;
      engine.jump(c.center[0], c.center[1], c.zoom, c.bearing, c.pitch);
    }
    for (const [id, o] of l.overlays) this.pushOverlay(engine, id, o);
    for (const [name, v] of l.classes) engine.set_class_opacity([name], v);
    for (const [id, p] of l.pictures) this.pushPicture(engine, id, p, true);
    for (const [id, p] of l.layers) this.pushLayer(engine, id, p, true);
    engine.set_profile(LEVEL[l.quality]);
    for (const [id, o] of l.thematic) this.pushThematic(engine, id, o);
    if (l.wind) pushWind(engine, l.wind, 0);
    pushFlyers(engine, l.flyers);
    for (const [id, v] of l.overlayOpacity) this.pushOpacity(engine, id, v);
    this.ambience.push(engine);
    if (radiusOf(this.o.dataset)) this.bodySky.push(engine);
    if (this.company.get()) this.company.push(engine);
    if (l.compare !== null) engine.set_compare(l.compare);
    // After the camera, whose movements end them.
    engine.set_spin(l.spin);
    this.show?.resume(engine);
    return engine;
  }

  /** Gives the engine what has come, for so many ms. */
  private receive(ms: number): void {
    const until = performance.now() + ms;
    try {
      while (this.arrived.length) {
        this.engine.tile_ready(...this.arrived.shift()!);
        if (performance.now() >= until) return;
      }
    } catch (e) {
      // The worker has checked the data, so this is the engine itself.
      this.lost(String(e));
    }
  }

  private lost(message: string): void {
    // Without an engine the map is still starting and `start` reports failures.
    if (this.dead || this.recovering || this.broken || !this.engine) return;
    this.recovering = true;
    this.arrived.length = 0;
    const old = this.engine;
    const c = this.last;
    this.engine = standIn([...c.center, c.zoom, c.bearing, c.pitch]);
    try {
      old.free();
    } catch {
      // A failed engine cannot always be released.
    }
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    void this.recover(message);
  }

  private async recover(message: string): Promise<void> {
    const now = performance.now();
    this.losses = [...this.losses.filter((t) => now - t < 60_000), now];
    this.emit('error', { code: 'gpu', message: `The graphics device was lost: ${message}` });
    // A device that dies again and again is not worth a loop.
    if (this.losses.length > 4) return this.giveUp('The graphics device keeps failing');
    await new Promise((r) => setTimeout(r, 100 * this.losses.length));
    if (this.dead) return;
    // Some systems offer WebGPU and then fail to show a picture with it.
    if (this.losses.length > 1 && (this.o.backend ?? 'auto') === 'auto') this.backend = 'webgl2';
    try {
      const engine = await this.build(this.backend);
      if (this.dead) return engine.free();
      this.engine = engine;
      // Tiles come back from the HTTP cache.
      this.loader.update(new Uint32Array());
      for (const p of this.pictures.values()) p.update(new Uint32Array());
      this.recovering = false;
      this.wake();
    } catch (e) {
      this.giveUp(String(e));
    }
  }

  private giveUp(message: string): void {
    this.broken = true;
    this.recovering = false;
    this.show?.stop();
    this.emit('error', { code: 'unsupported', message });
  }

  // ----------------------------------------------------------- frames --

  private wake(): void {
    if (this.raf || this.film || this.dead || this.recovering || this.broken) return;
    this.raf = requestAnimationFrame((t) => {
      this.raf = 0;
      this.draw(t);
    });
  }

  private draw(now: number): void {
    if (this.film || this.dead || this.recovering || this.broken) return;
    // requestAnimationFrame may lag behind the clock used for gestures.
    now = Math.max(now, performance.now() - 32);
    try {
      this.gestures?.step(now);
      this.receive(this.moving ? UPLOAD : Infinity);
      if (this.recovering) return;
      this.show?.step(now);
      if (this.engine.needs_frame()) {
        const resting = this.engine.idle();
        const background = !this.engine.changing() && !this.gestures?.active;
        // The background asks for every frame of the screen and gets as many as the profile allows.
        if (background && now - (this.frames.at(-1) ?? 0) < pace(this.look.quality) - 4) return this.wake();
        if (this.calm && now - (this.frames.at(-1) ?? 0) < CALM) return this.wake();
        const start = performance.now();
        const drawn = this.engine.frame(now);
        // The canvas is not ready or the GPU is behind: the same frame later.
        if (!drawn) {
          this.behind = true;
          return this.wake();
        }
        this.drawn++;
        const cost = performance.now() - start;
        this.push(this.costs, cost, 60);
        this.push(this.frames, now, 240);
        if (this.sharpness.frame(now, cost, this.moving && !background, this.behind)) {
          // Fewer pixels help at once; more of them wait until the map stands: the change itself takes a frame.
          if (this.sharpness.ratio < this.size.ratio) this.refit(now);
        }
        this.behind = false;
        // The canvas can be read only until the browser has shown it.
        if (this.sitter && this.engine.complete()) this.sit();
        // One frame may be all a change needs: its end is announced as well. Frames of the background end nothing.
        if (!resting) this.wasIdle = false;
      }
      this.loader.update(this.engine.wanted());
      for (const [id, p] of this.pictures) p.update(this.engine.picture_wanted(id));
    } catch (e) {
      console.error('Jafari Map Engine failed', e);
      return this.lost(String(e));
    }
    this.report();
    if (this.engine.needs_frame() || this.gestures?.active || this.arrived.length) this.wake();
  }

  /** The globe as it is on the screen, for the ball of the map that is left: pixels of a square around it. */
  private async portray(): Promise<{ side: number; rgba: Uint8Array } | null> {
    const picture = await new Promise<OffscreenCanvas | null>((r) => {
      this.sitter = r;
      // The same size again: a frame is drawn, although nothing has changed.
      this.engine.resize(this.size.width, this.size.height, this.size.ratio);
      this.wake();
    });
    if (!picture || this.dead) return null;
    const file = await (await picture.convertToBlob({ type: 'image/png' })).arrayBuffer();
    if (this.dead) return null;
    return { side: picture.width, rgba: (await this.pool.prepare(PICTURE, file, 0, 0)).prepared };
  }

  private sit(): void {
    const done = this.sitter!;
    this.sitter = null;
    const [x, y, radius] = this.engine.globe() as unknown as [number, number, number];
    if (!(radius > 0)) return done(null);
    const k = this.canvas.width / this.size.width;
    const half = radius * MARGIN;
    const side = Math.min(1024, Math.max(64, Math.ceil((2 * half * k) / 4) * 4));
    const out = new OffscreenCanvas(side, side);
    const pen = out.getContext('2d');
    if (!pen) return done(null);
    pen.drawImage(this.canvas, (x - half) * k, (y - half) * k, 2 * half * k, 2 * half * k, 0, 0, side, side);
    done(out);
  }

  /** The new size clears the canvas: its first frame comes at once. */
  private refit(now: number): void {
    // A film keeps its size to the end.
    if (this.film) return;
    this.size.ratio = this.sharpness.ratio;
    this.engine.resize(this.size.width, this.size.height, this.size.ratio);
    this.engine.frame(now);
  }

  /** A slow device moves the map with fewer pixels and gets all of them when it stands. */
  private rest(on: boolean): void {
    clearTimeout(this.resting);
    if (!on) {
      this.sharpness.rest(false);
      if (this.sharpness.ratio !== this.size.ratio) this.refit(performance.now());
      return;
    }
    if (this.film) return;
    this.resting = setTimeout(() => {
      // What moves over a standing map is drawn all the time.
      if (this.dead || this.recovering || this.broken || this.moving || this.engine.ambient()) return;
      this.sharpness.rest(true);
      if (this.sharpness.ratio !== this.size.ratio) this.refit(performance.now());
    }, 200);
  }

  private push(list: number[], v: number, max: number): void {
    list.push(v);
    if (list.length > max) list.shift();
  }

  private report(): void {
    for (const m of this.markers) m.update();
    this.company.look(this.engine);
    const c = this.camera();
    // The engine ends it with any other movement.
    this.look.spin = this.engine.spin();
    const p = this.last;
    const same = c.zoom === p.zoom && c.bearing === p.bearing && c.pitch === p.pitch && c.center[0] === p.center[0] && c.center[1] === p.center[1];
    if (!same) {
      this.last = c;
      if (!this.moving) this.rest(false);
      this.moving = true;
      this.emit('move', c);
    }
    if (this.moving && !this.engine.moving() && !this.gestures?.active) {
      this.moving = false;
      this.rest(true);
      this.emit('moveend', c);
    }
    const idle = this.engine.idle() && !this.gestures?.active;
    if (idle && !this.wasIdle) {
      if (!this.announced) {
        this.announced = true;
        this.emit('load', undefined);
      }
      this.emit('idle', undefined);
      if (this.hoverAt) this.hoverMoved(this.hoverAt);
    }
    this.wasIdle = idle;
  }

  private measure(): void {
    if (this.film) return void (this.size = { width: this.film.width, height: this.film.height, ratio: this.film.ratio });
    const r = this.o.container.getBoundingClientRect();
    this.sharpness.moved(devicePixelRatio);
    this.size = { width: Math.max(r.width, 1), height: Math.max(r.height, 1), ratio: this.sharpness.ratio };
  }

  private watchRatio(): void {
    const media = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
    media.addEventListener('change', () => (this.resize(), this.watchRatio()), { once: true, signal: this.off.signal });
  }

  private set(f: (e: Engine) => void): void {
    if (this.dead) return;
    f(this.engine);
    this.wake();
  }

  private emit<E extends keyof MapEvents>(e: E, v: MapEvents[E]): void {
    if (this.dead || (this.away && e !== 'error')) return;
    for (const f of [...this.handlers[e]]) {
      try {
        f(v);
      } catch (err) {
        // A listener must not stop the map.
        console.error(err);
      }
    }
  }

  // ------------------------------------------------------------ hover --

  private hoverMoved(at: Point | null): void {
    this.hoverAt = at;
    clearTimeout(this.hoverTimer);
    const body = at && !this.moving ? this.company.hit(at, false) : null;
    if (body !== this.bodyHovered) {
      this.bodyHovered = body;
      this.emit('bodyhover', body);
      if (body) this.point(true);
    }
    if (!at) {
      this.point(false);
      return this.setHover(null);
    }
    if (body) return this.setHover(null);
    // Rests for a moment, so that crossing the map costs nothing.
    this.hoverTimer = setTimeout(() => {
      if (this.dead || this.recovering || this.moving || !this.hoverAt) return;
      this.setHover(this.queryFeatures(this.hoverAt, 2)[0] ?? null);
      const [top] = this.queryOverlays(this.hoverAt, 2);
      if (top && top.type !== 'line' && top.type !== 'area') this.point(true);
      else this.point(this.hovered?.layer === 'poi' || this.hovered?.layer === 'place');
    }, 40);
  }

  private point(on: boolean): void {
    if (this.o.interactive !== false) this.box.style.cursor = on ? 'pointer' : 'grab';
  }

  private setHover(f: PickedFeature | null): void {
    if (f?.id === this.hovered?.id && f?.class === this.hovered?.class) return;
    this.hovered = f;
    this.emit('hover', f);
  }

  // ----------------------------------------------------------- camera --

  camera(): Camera {
    const c = this.engine.camera();
    return { center: [c[0]!, c[1]!], zoom: c[2]!, bearing: c[3]!, pitch: c[4]! };
  }

  isMoving(): boolean {
    // `moving` follows the frames; an animation just started has drawn none yet.
    return this.moving || this.engine.moving();
  }

  private merge(c: Partial<Camera>, from: Float64Array): [number, number, number, number, number] {
    const v: [number, number, number, number, number] = [
      c.center?.[0] ?? from[0]!, c.center?.[1] ?? from[1]!, c.zoom ?? from[2]!, c.bearing ?? from[3]!, c.pitch ?? from[4]!,
    ];
    finite(...v);
    return v;
  }

  jumpTo(c: Partial<Camera>): void {
    const v = this.merge(c, this.engine.camera());
    this.show?.stop();
    this.set((e) => e.jump(...v));
  }

  easeTo(c: Partial<Camera>, ms = 500): void {
    const v = this.merge(c, this.engine.target());
    this.show?.stop();
    this.set((e) => e.ease(...v, this.now(), ms));
  }

  flyTo(c: Partial<Camera>): void {
    const v = this.merge(c, this.engine.target());
    this.show?.stop();
    this.set((e) => e.fly(...v, this.now()));
  }

  private now(): number {
    return this.film?.now ?? performance.now();
  }

  prepare(cameras: readonly Partial<Camera>[]): void {
    if (!Array.isArray(cameras) || cameras.length > 32) throw new TypeError('prepare takes at most 32 cameras');
    const from = this.engine.camera();
    const all = Float64Array.from(cameras.flatMap((c) => this.merge(c, from)));
    this.set((e) => e.expect(all));
  }

  fitBounds(b: Bounds, o: { padding?: number | Padding; maxZoom?: number } = {}): void {
    finite(...b);
    const p = full(o.padding ?? 32);
    const [lng, lat, zoom, bearing, pitch] = this.engine.fit(...b, p.top, p.right, p.bottom, p.left, o.maxZoom ?? 18);
    this.flyTo({ center: [lng!, lat!], zoom: zoom!, bearing: bearing!, pitch: pitch! });
  }

  setPadding(p: Padding): void {
    const v = full(p);
    finite(v.top, v.right, v.bottom, v.left);
    this.look.padding = v;
    this.set((e) => e.set_padding(v.top, v.right, v.bottom, v.left));
  }

  project(p: LngLat): Point {
    const v = this.engine.project(p[0], p[1]);
    return [v[0]!, v[1]!];
  }

  unproject(p: Point): LngLat {
    const v = this.engine.unproject(p[0], p[1]);
    return [v[0]!, v[1]!];
  }

  private pivot(): Point {
    const p = this.look.padding;
    return [(this.size.width + p.left - p.right) / 2, (this.size.height + p.top - p.bottom) / 2];
  }

  queryFeatures(point: Point, radius = 4): PickedFeature[] {
    const v = this.engine.query(point[0], point[1], radius);
    const out: PickedFeature[] = [];
    for (let i = 0; i + 5 < v.length; i += 6) {
      out.push({
        id: v[i] as string,
        class: v[i + 1] as string,
        name: v[i + 2] as string,
        layer: v[i + 3] as string,
        position: [v[i + 4] as number, v[i + 5] as number],
      });
    }
    return out;
  }

  // ------------------------------------------------------- appearance --

  setTheme(t: Theme): void {
    this.dress(t, null);
  }

  setStyle(s: MapStyle): void {
    const sheet = sheetOf(s);
    this.dress(sheet.theme, sheet);
  }

  private dress(theme: Theme, style: StyleSheet | null): void {
    const old = this.look.style;
    this.look.theme = theme;
    this.look.style = style;
    this.tint();
    this.set((e) => {
      e.set_theme(theme === 'light');
      if (old === style) return;
      this.pushPalettes(e);
      this.pushRelief(e);
    });
  }

  setProfile(p: Profile): void {
    this.look.quality = qualityOf(p);
    this.sharpness.use(this.look.quality);
    if (this.dead) return;
    this.engine.set_profile(LEVEL[this.look.quality]);
    this.engine.set_budget(this.sharpness.budget);
    this.resize();
    this.wake();
  }

  setLanguage(l: Language): void {
    this.look.language = l;
    this.box.setAttribute('aria-label', LABEL[l]);
    this.set((e) => e.set_language(l));
  }

  setGroupVisible(group: LayerGroup, on: boolean): void {
    if (!GROUPS.includes(group)) throw new TypeError(`Unknown layer group: ${group}`);
    if (on) this.look.hidden.delete(group);
    else this.look.hidden.add(group);
    this.set((e) => e.set_visible(group, on));
  }

  setGroupOpacity(group: LayerGroup, opacity: number): void {
    if (!GROUPS.includes(group)) throw new TypeError(`Unknown layer group: ${group}`);
    const v = share(opacity);
    this.look.opacity.set(group, v);
    this.set((e) => e.set_opacity(group, v));
  }

  setClassOpacity(classes: readonly string[], opacity: number): void {
    const names = checkClasses(classes);
    const v = share(opacity);
    for (const n of names) {
      if (v < 1) this.look.classes.set(n, v);
      else this.look.classes.delete(n);
    }
    this.set((e) => e.set_class_opacity(names, v));
  }

  setPalette(p: Partial<Record<Theme, Palette>> | null): void {
    this.look.palettes = flattenPalettes(p);
    this.set((e) => this.pushPalettes(e));
  }

  private pushPalettes(e: Engine): void {
    const { palettes, style } = this.look;
    for (const theme of ['dark', 'light'] as const) {
      const below = style?.theme === theme ? style.palette : null;
      const above = palettes[theme];
      // The last of two colours of one name counts.
      const names = [...(below?.names ?? []), ...above.names];
      const parts = Uint8Array.from([...(below?.parts ?? []), ...above.parts]);
      e.set_palette(theme === 'light', names, parts, Uint32Array.from([...(below?.colors ?? []), ...above.colors]));
    }
  }

  setBuildings3d(on: boolean): void {
    this.look.buildings3d = on;
    this.set((e) => e.set_buildings_3d(on));
  }

  setDisputedBorders(style: 'solid' | 'dashed'): void {
    if (style !== 'solid' && style !== 'dashed') throw new TypeError(`Unknown style of borders: ${String(style)}`);
    this.look.disputedDashed = style === 'dashed';
    this.set((e) => e.set_disputed_dashed(style === 'dashed'));
  }

  setProjection(p: Projection): void {
    this.look.projection = p;
    this.set((e) => e.set_globe(p === 'globe'));
  }

  setRelief(r: Partial<Relief>): void {
    const exaggeration = r.exaggeration ?? this.look.relief.exaggeration!;
    if (!(typeof exaggeration === 'number' && exaggeration >= 1 && exaggeration <= 3)) throw new TypeError('exaggeration is a number from 1 to 3');
    if (!this.o.dataset.terrain) return;
    const old = this.look.relief;
    const next: Relief = {
      shading: r.shading ?? old.shading,
      contours: r.contours ?? old.contours,
      surface: r.surface ?? old.surface,
      exaggeration,
      slopes: r.slopes ?? old.slopes!,
    };
    this.look.relief = next;
    this.set((e) => this.pushRelief(e));
  }

  private pushRelief(e: Engine): void {
    if (!this.o.dataset.terrain) return;
    const { shading, contours, surface, exaggeration, slopes } = this.relief();
    e.set_relief(shading, contours, surface);
    e.set_exaggeration(exaggeration!);
    e.set_slopes(!!slopes);
  }

  relief(): Relief {
    const { relief, style } = this.look;
    // What a map without heights cannot show is not on.
    return this.o.dataset.terrain ? { ...relief, ...style?.relief } : { ...relief };
  }

  atmosphere(): Atmosphere {
    return this.ambience.get();
  }

  setAtmosphere(a: Partial<Atmosphere>): void {
    this.ambience.set(a);
  }

  setSpin(speed: number): void {
    finite(speed);
    if (this.dead) return;
    this.show?.stop();
    this.set((e) => e.set_spin(speed));
    this.look.spin = this.recovering ? speed : this.engine.spin();
  }

  spin(): number {
    return this.look.spin;
  }

  setCompare(at: number | null): void {
    if (at !== null && !(typeof at === 'number' && at >= 0 && at <= 1)) throw new TypeError('The divider stands at a number from 0 to 1, or null');
    this.look.compare = at;
    this.set((e) => e.set_compare(at ?? NaN));
  }

  setWind(f: WindField | null, o?: { color?: string; density?: number; ms?: number }): void {
    const next = f && checkWind(f, o);
    if (this.dead || (!next && !this.look.wind)) return;
    this.look.wind = next;
    this.set((e) => (next ? pushWind(e, next, next.ms) : e.remove_wind()));
  }

  setSatellites(list: readonly SatelliteOrbit[] | null): void {
    this.putFlyers('satellites', list?.length ? flatSatellites(list) : null);
  }

  setAircraft(list: readonly AircraftFix[] | null): void {
    this.putFlyers('aircraft', list?.length ? flatAircraft(list) : null);
  }

  setShips(list: readonly ShipFix[] | null): void {
    this.putFlyers('ships', list?.length ? flatShips(list) : null);
  }

  private putFlyers(what: 'satellites' | 'aircraft' | 'ships', next: { numbers: Float64Array; colors: Uint8Array } | null): void {
    const { flyers } = this.look;
    if (this.dead || (!next && !flyers[what])) return;
    flyers[what] = next;
    const { numbers, colors } = next ?? { numbers: new Float64Array(), colors: new Uint8Array() };
    this.set((e) => {
      e[`set_${what}`](numbers, colors);
      // The first of them brings the layer, and the choice may be older.
      if (flyers.chosen) e.choose_flyer(kindOf(flyers.chosen), flyers.chosen.key);
    });
    clearInterval(this.flyersTimer);
    // Where nothing moves by itself they still have to be where they are.
    if (flyers.satellites || flyers.aircraft || flyers.ships) this.flyersTimer = setInterval(() => {
      if (!this.engine.ambient() && document.visibilityState === 'visible') this.set((e) => e.renew_flyers());
    }, 5000);
  }

  chooseFlyer(f: FlyerRef | null): void {
    this.look.flyers.chosen = f && { ...f };
    this.set((e) => e.choose_flyer(kindOf(f), f?.key ?? 0));
  }

  queryFlyers(point: Point, radius = 6): FlyerRef[] {
    finite(...point, radius);
    const v = this.engine.flyers_at(point[0], point[1], radius);
    return Array.from({ length: v.length >> 1 }, (_, i) => ({ kind: KINDS[v[i * 2]!]!, key: v[i * 2 + 1]! }));
  }

  flyer(f: FlyerRef): FlyerPlace | null {
    const [lng, lat, altitude, speed] = this.engine.flyer(kindOf(f), f.key);
    return speed === undefined ? null : { position: [lng!, lat!], altitude: altitude!, speed };
  }

  play(shots: readonly Shot[], o: PlayOptions = {}): Playback {
    const list = checkShots(shots, o, moment);
    this.show?.stop();
    return this.lead((stage) => new Player(list, o, stage));
  }

  setSunVector(v: SunVector | null): void {
    this.bodySky.setSun(v);
    if (radiusOf(this.o.dataset)) this.set((e) => this.bodySky.pushSun(e));
  }

  setReliefShadows(on: boolean): void {
    this.bodySky.setShadows(on);
    if (radiusOf(this.o.dataset)) this.set((e) => e.set_relief_shadows(on));
  }

  setBodyInSky(b: BodyInSky | null): void {
    const old = this.bodySky.ids();
    this.bodySky.setBody(b);
    if (radiusOf(this.o.dataset)) this.set((e) => this.bodySky.pushBodies(e, old));
  }

  setNeighbour(n: Neighbour | null): void {
    this.company.set(n);
  }

  neighbour(): NeighbourSpot | null {
    return this.company.at();
  }

  travelTo(o: TravelOptions): Passage {
    if (this.dead || this.broken || !this.engine) throw new Error('The map cannot be drawn');
    if (this.away) throw new Error('The map is on its way to another world already');
    if (this.film) throw new Error('The map is being recorded');
    const id = worldOf(o.dataset);
    if (!id) throw new TypeError(`Unknown world: ${String(o.dataset.body?.id)}`);
    const c = o.camera;
    finite(...c.center, c.zoom, c.bearing, c.pitch);
    // Checks that it is another one.
    if (this.company.get()?.id !== id) this.company.set({ id });
    const { baseUrl, apiKey, backend, container, attribution, interactive, reducedMotion } = this.o;
    const { quality, theme, language } = this.look;
    const next = new WebMap({
      baseUrl, theme, language,
      ...(apiKey !== undefined && { apiKey }), ...(backend !== undefined && { backend }), ...(attribution !== undefined && { attribution }),
      ...(interactive !== undefined && { interactive }), ...(reducedMotion !== undefined && { reducedMotion }),
      ...(o.options?.profile === undefined && { quality }),
      ...o.options,
      container, dataset: o.dataset, center: [...c.center], zoom: c.zoom, bearing: c.bearing, pitch: c.pitch,
    });
    this.show?.stop();
    this.engine.stop();
    this.moving = false;
    this.hoverMoved(null);
    this.emit('neighbour', null);
    const focused = this.box.contains(document.activeElement);
    this.away = true;
    this.aside(true);
    next.aside(true);
    next.box.style.opacity = '0';
    const { width: w, height: h } = this.size;
    const at = this.camera();
    let ready = false;
    let trouble: unknown = new Error('The other world did not load');
    let descends = false;
    let flown = false;
    let portrait: 'none' | 'coming' | 'there' | null = null;
    const still = this.reduced || this.look.projection !== 'globe';
    const way = new Crossing({
      engine: () => this.engine,
      wake: () => this.wake(),
      from: [...at.center, at.zoom, at.bearing, at.pitch],
      guess: [w / 2, h / 2, Math.min(w, h) * 0.38, 0.24, c.center[0], c.center[1], c.bearing, 0],
      still,
    }, {
      engine: () => (ready && !next.dead && !next.recovering ? next.engine : null),
      begun: () => ready && next.drawn > 0,
      loaded: () => next.announced,
      portrait: () => {
        if (portrait || !ready || !next.announced) return portrait ?? 'coming';
        portrait = 'coming';
        next.portray().then((p) => {
          const there = !!p && !this.dead && !this.recovering && this.show === way && this.engine.set_arrival(p.side, p.rgba);
          portrait = there ? 'there' : 'none';
        }, () => (portrait = 'none'));
        return portrait;
      },
      calm: (on) => {
        next.calm = on;
      },
      veil: (v) => {
        next.box.style.opacity = String(v);
        // Nearly all of the first map is hidden: the way to the ground goes on without a stop.
        if (v < 0.6 || !descends || flown) return;
        flown = true;
        next.flyTo(c);
      },
    });
    if (!still) void this.company.leave();
    this.show = way;
    const off = new AbortController();
    document.addEventListener('keydown', (e) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      way.back();
    }, { signal: off.signal, capture: true });
    void next.start().then(() => {
      if (next.dead) return;
      o.prepare?.(next);
      const old = this.company.get();
      const own = worldOf(this.o.dataset);
      // This world becomes the ball there.
      if (own && old && !next.company.get()) next.company.set({ ...old, id: own });
      // The way ends at a whole globe; what is nearer comes after it.
      const low = still ? 0 : next.engine.passage_depth(Float64Array.of(...c.center, c.zoom, c.bearing, c.pitch));
      descends = low > 0.3 || (!still && c.pitch > 0);
      if (descends) {
        next.engine.jump(...c.center, c.zoom - low, c.bearing, 0);
        next.prepare([c]);
      }
      ready = true;
    }).catch((e: unknown) => {
      trouble = e;
      way.fail();
    });
    next.on('error', (e) => {
      if (e.code !== 'unsupported') return;
      trouble = new Error(e.message);
      way.fail();
    });
    const done = way.end.then((how) => {
      off.abort();
      if (this.show === way) this.show = null;
      if (how === 'there') {
        next.aside(false);
        next.box.style.opacity = '';
        if (focused) next.box.focus({ preventScroll: true });
        this.destroy();
        next.calm = false;
        if (descends && !flown) next.flyTo(c);
        return next;
      }
      next.destroy();
      this.away = false;
      if (this.dead) return null;
      // Nobody has seen the camera move, so nobody hears that it is back; a frame that is still to come would tell it.
      this.last = this.camera();
      if (this.moving) {
        this.moving = false;
        this.rest(true);
      }
      this.aside(false);
      if (focused) this.box.focus({ preventScroll: true });
      this.emit('neighbour', this.neighbour());
      this.wake();
      if (how === 'failed') throw trouble;
      return null;
    });
    return { done, back: () => way.back() };
  }

  /** One of two maps in a container: nobody can touch or focus it, and its markers and credits are not seen. */
  private aside(on: boolean): void {
    this.box.inert = on;
    this.markerLayer.style.opacity = on ? '0' : '';
    this.markerLayer.style.transition = 'opacity 200ms';
  }

  flight(path: readonly Waypoint[]): Playback {
    const flat = flatPath(path);
    if (!radiusOf(this.o.dataset)) throw new TypeError('A flight is over another body than the Earth');
    this.show?.stop();
    return this.lead((stage) => new Flyover(flat, stage));
  }

  private lead(make: (stage: Stage) => Led): Playback {
    const show = make({
      engine: () => this.engine,
      camera: () => this.camera(),
      reduced: () => this.reduced,
      sun: () => {
        const { sun } = this.ambience.get();
        return sun instanceof Date ? sun : null;
      },
      shine: (at) => this.ambience.shineAt(at),
      wake: () => this.wake(),
      now: () => this.now(),
    });
    if (this.dead || this.broken) show.stop();
    else this.show = show;
    void show.done.then(() => {
      if (this.show === show) this.show = null;
    });
    return show;
  }

  setSelected(ids: readonly string[]): void {
    this.look.buildings.selected = checkSelected(ids);
    this.set((e) => pushBuildings(e, this.look.buildings));
  }

  setBuildingColors(c: BuildingColors | null): void {
    this.look.buildings.colors = flattenColors(c);
    this.set((e) => pushBuildings(e, this.look.buildings));
  }

  elevation(p: LngLat): number | null {
    finite(...p);
    const v = this.engine.elevation(p[0], p[1]);
    return Number.isFinite(v) ? v : null;
  }

  setOverlay(id: string, o: Overlay | null): void {
    const { overlays, thematic } = this.look;
    const fresh = !o ? null : isThematic(o) ? checkThematic(o) : flatten(o);
    if (this.dead) return;
    // One id, one overlay, also when it becomes another type.
    if (overlays.has(id) && !(fresh && 'kind' in fresh)) this.set((e) => e.remove_overlay(id));
    if (thematic.has(id) && thematic.get(id)!.type !== o?.type) this.set((e) => e.remove_thematic(id));
    const known = overlays.delete(id) || thematic.delete(id);
    if (!(fresh && !('kind' in fresh) && fresh.type === 'events')) this.look.moments.delete(id);
    if (!fresh) {
      if (known && !this.pictured(id)) this.look.overlayOpacity.delete(id);
      return;
    }
    if ('kind' in fresh) overlays.set(id, fresh);
    else thematic.set(id, fresh);
    this.set((e) => {
      if ('kind' in fresh) this.pushOverlay(e, id, fresh);
      else this.pushThematic(e, id, fresh);
      const v = this.look.overlayOpacity.get(id);
      if (v !== undefined) this.pushOpacity(e, id, v);
    });
  }

  private pushThematic(e: Engine, id: string, o: Thematic): void {
    pushThematic(e, id, o);
    const m = this.look.moments.get(id);
    // The start of the times may be another one than that of the old events.
    if (m && o.type === 'events') pushMoment(e, id, o, m);
  }

  setOverlayTime(id: string, at: number, o?: { flare?: number; rest?: number }): void {
    const m = checkMoment(at, o);
    const events = this.look.thematic.get(id);
    if (this.dead || events?.type !== 'events') return;
    this.look.moments.set(id, m);
    this.set((e) => pushMoment(e, id, events, m));
  }

  private pushOpacity(e: Engine, id: string, v: number): void {
    if (this.look.thematic.has(id)) e.set_thematic_opacity(id, v);
    if (this.look.overlays.has(id) || this.pictured(id)) e.set_overlay_opacity(id, v);
  }

  private pushOverlay(e: Engine, id: string, o: FlatOverlay): void {
    e.set_overlay(id, o.kind, o.coords, o.parts, o.polygons, o.color, o.width, o.outlineColor, o.outline, o.order);
    const s = o.style;
    if (s) e.style_overlay(id, s.counts, s.colors, s.widths, s.icons, s.names, s.ink, s.inks);
    if (o.labels) e.name_overlay(id, o.labels.names, o.labels.ink);
    if (o.cluster) e.cluster_overlay(id, o.cluster.radius, o.cluster.maxZoom, o.cluster.minPoints, o.cluster.textColor);
    const r = o.rings;
    if (r) e.ring_overlay(id, r.ends, r.partColors, r.partCounts, r.colors, r.background, r.track);
  }

  setImageOverlay(id: string, o: ImageOverlay | null): void {
    const next = o && checkPicture(o, this.o.baseUrl);
    if (this.dead) return;
    if (this.look.layers.has(id)) this.dropPicture(id);
    const old = this.look.pictures.get(id);
    if (!old && !next) return;
    if (next && old && sameTiles(old, next)) {
      this.look.pictures.set(id, { ...old, opacity: next.opacity, order: next.order, night: next.night, poles: next.poles, side: next.side, fade: next.fade });
      return this.set((e) => this.pushPicture(e, id, next, false));
    }
    if (!next) return this.dropPicture(id);
    this.look.pictures.set(id, next);
    this.load(id, next, !!old);
    this.set((e) => this.pushPicture(e, id, next, true));
  }

  setPlanetLayer(id: string, layer: PlanetLayer | null): void {
    if (!radiusOf(this.o.dataset)) throw new TypeError('The dataset is of the Earth: use setImageOverlay');
    const next = layer && checkLayer(layer, this.o.baseUrl);
    if (this.dead) return;
    if (this.look.pictures.has(id)) this.dropPicture(id);
    const old = this.look.layers.get(id);
    if (!next) return void (old && this.dropPicture(id));
    this.look.layers.set(id, next);
    const known = !!old && sameFiles(old, next);
    if (!known) this.load(id, next, !!old);
    this.set((e) => this.pushLayer(e, id, next, !known));
  }

  private pictured(id: string): boolean {
    return this.look.pictures.has(id) || this.look.layers.has(id);
  }

  private dropPicture(id: string): void {
    this.pictures.get(id)?.close();
    this.pictures.delete(id);
    this.look.pictures.delete(id);
    this.look.layers.delete(id);
    if (!this.look.overlays.has(id) && !this.look.thematic.has(id)) this.look.overlayOpacity.delete(id);
    this.set((e) => e.remove_picture(id));
  }

  /** Starts to load the tiles of a picture; `again`: those of its last version are on the map. */
  private load(id: string, from: Pick<FlatPicture, 'url'>, again: boolean): void {
    this.pictures.get(id)?.close();
    const { apiKey } = this.o;
    const loader = new PictureLoader(from, apiKey ? { Authorization: `Bearer ${apiKey}` } : {}, this.pool, {
      tile: (z, x, y, rgba) => {
        try {
          this.engine.picture_ready(id, z, x, y, rgba);
        } catch (e) {
          return this.lost(String(e));
        }
        this.wake();
      },
      error: (e) => this.emit('error', e),
      late: again ? () => this.set((e) => e.expire_picture(id)) : null,
    });
    this.pictures.set(id, loader);
  }

  private pushLayer(e: Engine, id: string, l: FlatLayer, fresh: boolean): void {
    e.set_planet_layer(id, l.zooms, l.opacity, l.order, fresh);
    const v = this.look.overlayOpacity.get(id);
    if (v !== undefined) e.set_overlay_opacity(id, v);
  }

  private pushPicture(e: Engine, id: string, p: FlatPicture, fresh: boolean): void {
    e.set_picture(id, p.bounds, p.minZoom, p.maxZoom, p.opacity, p.order, p.night, p.poles, p.side, p.detail, p.fade, fresh);
    const v = this.look.overlayOpacity.get(id);
    if (v !== undefined) e.set_overlay_opacity(id, v);
  }

  setOverlayOpacity(id: string, opacity: number): void {
    const v = share(opacity);
    if (!this.look.overlays.has(id) && !this.pictured(id) && !this.look.thematic.has(id)) return;
    this.look.overlayOpacity.set(id, v);
    this.set((e) => this.pushOpacity(e, id, v));
  }

  queryOverlays(point: Point, radius = 4): OverlayHit[] {
    finite(...point, radius);
    const own = this.look.thematic.size > 0 ? this.hits(this.engine.query_thematic(point[0], point[1], radius)) : [];
    const all = this.hits(this.engine.query_overlays(point[0], point[1], radius));
    if (!own.length) return all;
    // Points lie above flows, areas above cells.
    const low = all.findIndex((h) => h.type === 'line' || h.type === 'area');
    const at = low < 0 ? all.length : low;
    const cells = own.findIndex((h) => h.type === 'hex');
    const flows = cells < 0 ? own.length : cells;
    return [...all.slice(0, at), ...own.slice(0, flows), ...all.slice(at), ...own.slice(flows)];
  }

  private hits(v: unknown[]): OverlayHit[] {
    const out: OverlayHit[] = [];
    for (let i = 0; i + 11 < v.length; i += 12) {
      const [kind, count, index, zoom, lng, lat, w, s, e, n] = v.slice(i + 1, i + 11) as [number, number, number, number, number, number, number, number, number, number];
      out.push({
        overlay: v[i] as string,
        type: kind === 0 ? 'line' : kind === 1 ? 'area' : kind === 3 ? 'flow' : kind === 4 ? 'hex' : count > 1 ? 'cluster' : 'point',
        index: index < 0 ? null : index,
        count,
        members: Array.from(v[i + 11] as Uint32Array),
        position: [lng, lat],
        bounds: [w, s, e, n],
        zoom: zoom < 0 ? null : zoom,
      });
    }
    return out;
  }

  addMarker(o: MarkerOptions): Marker {
    const m = new DomMarker(o, this.markerLayer, {
      project: (p) => this.project(p),
      unproject: (p) => this.unproject(p),
      still: () => !this.moving,
      forget: () => this.markers.delete(m),
    });
    this.markers.add(m);
    m.update();
    return m;
  }

  private tint(): void {
    if (!this.creditLine) return;
    const light = this.look.theme === 'light';
    this.creditLine.style.color = light ? '#4a5568' : '#a9b4c6';
    this.creditLine.style.background = light ? '#ffffffd9' : '#0b1120d9';
  }

  private credits(): HTMLElement {
    const el = document.createElement('div');
    el.className = 'jafari-maps-attribution';
    el.style.cssText = 'position:absolute;right:0;bottom:0;padding:2px 8px;border-radius:8px 0 0 0;font:11px/16px Inter,system-ui,sans-serif;pointer-events:auto;cursor:default';
    for (const a of this.o.dataset.attribution ?? []) {
      // Only web links: the text comes from a server.
      const safe = /^https?:\/\//i.test(a.url);
      const item = document.createElement(safe ? 'a' : 'span');
      item.textContent = a.text;
      item.style.cssText = `color:inherit;text-decoration:none${el.childElementCount ? ';margin-left:8px' : ''}`;
      if (item instanceof HTMLAnchorElement) {
        item.href = a.url;
        item.target = '_blank';
        item.rel = 'noopener noreferrer';
      }
      el.append(item);
    }
    for (const type of ['pointerdown', 'wheel', 'keydown']) el.addEventListener(type, (e) => e.stopPropagation());
    return el;
  }

  // ------------------------------------------------------------- rest --

  on<E extends keyof MapEvents>(e: E, f: (v: MapEvents[E]) => void): () => void {
    this.handlers[e].add(f);
    // The picture may be complete before anybody could listen.
    if (e === 'load' && this.announced) queueMicrotask(() => this.handlers[e].has(f) && f(undefined as MapEvents[E]));
    return () => void this.handlers[e].delete(f);
  }

  stats(): MapStats {
    const now = performance.now();
    return {
      drawn: this.drawn,
      fps: this.frames.filter((t) => now - t <= 1000).length,
      frameMs: this.costs.length ? this.costs.reduce((a, b) => a + b, 0) / this.costs.length : 0,
      tiles: this.engine.tile_count(),
      gpuMemory: this.engine.gpu_bytes(),
      backend: this.backend,
      pixelRatio: this.size.ratio,
      ambient: this.engine.ambient(),
      recording: !!this.film,
    };
  }

  snapshot(type: 'image/png' | 'image/jpeg' = 'image/png', quality = 0.9): Promise<Blob> {
    return new Promise((resolve, reject) => {
      let tries = 120;
      const take = () => {
        if (this.dead || this.broken || !tries--) return reject(new Error('The map cannot be drawn'));
        // The browser keeps the picture of a canvas only until the end of the task that has drawn it.
        if (this.recovering || !this.engine.frame(performance.now())) return void requestAnimationFrame(take);
        this.canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('No picture'))), type, quality);
      };
      requestAnimationFrame(take);
    });
  }

  record(o: { width: number; height: number; ratio?: number }): Recording {
    if (this.dead || this.broken) throw new Error('The map cannot be drawn');
    if (this.film) throw new Error('The map is being recorded already');
    const side = (name: 'width' | 'height') => {
      const v = o[name];
      if (!(Number.isInteger(v) && v >= 16 && v <= 4096)) throw new TypeError(`${name} is a whole number from 16 to 4096`);
      return v;
    };
    const ratio = o.ratio ?? 1;
    if (!(typeof ratio === 'number' && ratio >= 0.5 && ratio <= 4)) throw new TypeError('ratio is a number from 0.5 to 4');
    const start = performance.now();
    const film = { width: side('width'), height: side('height'), ratio, now: start };
    const refit = () => {
      this.measure();
      if (!this.recovering && !this.broken) this.engine.resize(this.size.width, this.size.height, this.size.ratio);
      this.canvas.style.objectFit = this.film ? 'contain' : '';
    };
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    clearTimeout(this.resting);
    this.film = film;
    this.receive(Infinity);
    // Elements of the page have their places in another picture, and a gesture would move the camera of the film.
    this.markerLayer.style.visibility = 'hidden';
    this.box.style.pointerEvents = 'none';
    refit();
    return {
      frame: async (ms, take, wait = 4000) => {
        finite(ms, wait);
        film.now = Math.max(film.now, start + ms);
        const late = performance.now() + wait;
        let stepped = false;
        for (;;) {
          if (this.film !== film || this.dead || this.broken) throw new Error('The recording is over');
          const patient = performance.now() < late;
          if (!this.recovering) {
            // The canvas of an engine that was made anew.
            if (this.canvas.style.objectFit !== 'contain') refit();
            if (!stepped) this.show?.step(film.now);
            stepped = true;
            const drawn = this.engine.frame(film.now);
            this.loader.update(this.engine.wanted());
            for (const [id, p] of this.pictures) p.update(this.engine.picture_wanted(id));
            const whole = this.engine.complete();
            if (drawn && (whole || !patient)) {
              take(this.canvas);
              this.drawn++;
              this.report();
              return { whole };
            }
            if (!patient && performance.now() > late + 10_000) throw new Error('The map cannot be drawn');
          }
          await new Promise((r) => setTimeout(r, 4));
        }
      },
      stop: () => {
        if (this.film !== film) return;
        this.film = null;
        this.markerLayer.style.visibility = '';
        this.box.style.pointerEvents = '';
        if (this.dead) return;
        refit();
        this.frames.length = 0;
        this.wake();
      },
    };
  }

  resize(): void {
    if (this.film || this.dead || !this.engine) return;
    const old = this.size;
    this.measure();
    if (old.width === this.size.width && old.height === this.size.height && old.ratio === this.size.ratio) return;
    if (this.recovering || this.broken) return;
    this.engine.resize(this.size.width, this.size.height, this.size.ratio);
    // Resizing clears the canvas: draw before the browser shows it.
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.draw(performance.now());
  }

  destroy(): void {
    if (this.dead) return;
    this.show?.stop();
    this.dead = true;
    clearTimeout(this.resting);
    cancelAnimationFrame(this.raf);
    clearTimeout(this.hoverTimer);
    this.off.abort();
    this.observer?.disconnect();
    this.ambience.close();
    this.company.close();
    this.gestures?.close();
    for (const p of this.pictures.values()) p.close();
    this.pictures.clear();
    this.loader?.close();
    for (const m of [...this.markers]) m.remove();
    clearInterval(this.flyersTimer);
    this.box.remove();
    try {
      this.engine?.free();
    } catch {
      // Same as in `lost`.
    }
  }
}

interface MarkerHost {
  project(p: LngLat): Point;
  unproject(p: Point): LngLat;
  still(): boolean;
  forget(): void;
}

class DomMarker implements Marker {
  readonly element: HTMLElement;
  private readonly wrap = document.createElement('div');
  private at: LngLat;
  private dragging = false;
  private readonly off = new AbortController();

  constructor(
    private readonly o: MarkerOptions,
    layer: HTMLElement,
    private readonly host: MarkerHost,
  ) {
    finite(...o.position);
    this.at = [...o.position];
    this.element = o.element;
    this.wrap.style.cssText = 'position:absolute;left:0;top:0;pointer-events:auto;will-change:transform';
    this.wrap.append(o.element);
    layer.append(this.wrap);
    const signal = this.off.signal;
    // The map must not pan or click through a marker; the wheel still zooms.
    this.wrap.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      if (o.draggable && e.button === 0) this.drag(e);
    }, { signal });
    if (o.draggable) this.wrap.style.cursor = 'grab';
  }

  position(): LngLat {
    return [...this.at];
  }

  setPosition(p: LngLat): void {
    finite(...p);
    this.at = [...p];
    this.update();
  }

  update(): void {
    let [x, y] = this.host.project(this.at);
    const seen = x > -1e5;
    this.wrap.style.visibility = seen ? '' : 'hidden';
    if (!seen) return;
    if (this.host.still()) [x, y] = [Math.round(x), Math.round(y)];
    this.wrap.style.transform = `translate(${x}px,${y}px) translate(-50%,${this.o.anchor === 'bottom' ? '-100%' : '-50%'})`;
  }

  private drag(down: PointerEvent): void {
    if (this.dragging) return;
    this.dragging = true;
    const [x, y] = this.host.project(this.at);
    // The marker keeps its offset from the pointer.
    const grip: Point = [down.clientX - x, down.clientY - y];
    const stop = new AbortController();
    const signal = AbortSignal.any([stop.signal, this.off.signal]);
    this.wrap.setPointerCapture(down.pointerId);
    this.wrap.style.cursor = 'grabbing';
    let moved = false;
    this.wrap.addEventListener('pointermove', (e) => {
      if (e.pointerId !== down.pointerId) return;
      moved = true;
      this.at = this.host.unproject([e.clientX - grip[0], e.clientY - grip[1]]);
      this.update();
    }, { signal });
    const end = (e: PointerEvent) => {
      if (e.pointerId !== down.pointerId) return;
      stop.abort();
      this.dragging = false;
      this.wrap.style.cursor = 'grab';
      if (moved) this.o.onDragEnd?.(this.position());
    };
    this.wrap.addEventListener('pointerup', end, { signal });
    this.wrap.addEventListener('pointercancel', end, { signal });
  }

  remove(): void {
    this.off.abort();
    this.wrap.remove();
    this.host.forget();
  }
}
