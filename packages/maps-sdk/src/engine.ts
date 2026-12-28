import type { MapOptions } from './types.js';

/** The part of the wasm bindings that the SDK uses (crates/mapengine-wasm). */
export interface Engine {
  free(): void;
  resize(width: number, height: number, ratio: number): void;
  needs_frame(): boolean;
  frame(now: number): boolean;
  moving(): boolean;
  idle(): boolean;
  /** Everything the view needs is loaded, whether something moves or not. */
  complete(): boolean;
  camera(): Float64Array;
  target(): Float64Array;
  jump(lng: number, lat: number, zoom: number, bearing: number, pitch: number): void;
  ease(lng: number, lat: number, zoom: number, bearing: number, pitch: number, now: number, ms: number): void;
  fly(lng: number, lat: number, zoom: number, bearing: number, pitch: number, now: number): void;
  stop(): void;
  /** Puts the camera at a part of the time, 0..1, of the flight between two of them. */
  travel(from: Float64Array, to: Float64Array, k: number): void;
  travel_time(from: Float64Array, to: Float64Array): number;
  /** Five numbers for every camera that will be needed soon. */
  expect(cameras: Float64Array): void;
  /** The led camera stands. */
  rest(): void;
  /** False when something else has taken the camera since `travel`. */
  guided(): boolean;
  drag(x0: number, y0: number, x1: number, y1: number): void;
  /** Moves the map by CSS pixels from where it is going. */
  pan(x: number, y: number, now: number, ms: number): void;
  adjust(x: number, y: number, zoom: number, bearing: number, pitch: number): void;
  fling(vx: number, vy: number, zoom: number, bearing: number, x: number, y: number, now: number): void;
  fit(w: number, s: number, e: number, n: number, top: number, right: number, bottom: number, left: number, maxZoom: number): Float64Array;
  set_padding(top: number, right: number, bottom: number, left: number): void;
  project(lng: number, lat: number): Float64Array;
  unproject(x: number, y: number): Float64Array;
  /** Before anything else. */
  set_body(radius: number): void;
  /** 1 north, 2 south. */
  add_frame(frame: number, maxZoom: number): void;
  /** After `add_frame` and `set_terrain`. */
  add_terrain_frame(frame: number, maxZoom: number): void;
  /** 0 main, 1 north, 2 south. */
  body_frame(): number;
  /** First and last zoom of every frame, -1: no file. Removed like a picture. */
  set_planet_layer(id: string, zooms: Int8Array, opacity: number, order: number, fresh: boolean): void;
  /** z, x, y, …; z + 32 is a terrain tile, z + 64 a tile of contour lines; + 128 of the north, + 256 of the south frame. */
  wanted(): Uint32Array;
  tile_ready(z: number, x: number, y: number, prepared: Uint8Array, blob: Uint8Array): void;
  tile_empty(z: number, x: number, y: number): void;
  tile_broken(z: number, x: number, y: number): void;
  set_budget(bytes: number): void;
  set_theme(light: boolean): void;
  set_language(l: string): void;
  set_visible(group: string, on: boolean): void;
  set_buildings_3d(on: boolean): void;
  set_disputed_dashed(on: boolean): void;
  set_globe(on: boolean): void;
  set_terrain(bbox: Float64Array, maxZoom: number): void;
  set_relief(shading: boolean, contours: boolean, surface: boolean): void;
  set_slopes(on: boolean): void;
  /** 1..3. */
  set_exaggeration(times: number): void;
  /** NaN when not known. */
  elevation(lng: number, lat: number): number;
  set_reduced_motion(on: boolean): void;
  set_overlay(id: string, kind: number, coords: Float64Array, parts: Uint32Array, polygons: Uint32Array, color: Float32Array, width: number, outlineColor: Float32Array, outline: number, order: number): void;
  remove_overlay(id: string): void;
  cluster_overlay(id: string, radius: number, maxZoom: number, minPoints: number, textColor: Float32Array): void;
  /** A name for every point, `''` for none; empty `ink`: the colour of the map's own names. */
  name_overlay(id: string, names: string[], ink: Float32Array): void;
  /** `ends`: where the parts of every point end in `partColors` and `partCounts`. After `style_overlay`. */
  ring_overlay(id: string, ends: Uint32Array, partColors: Uint8Array, partCounts: Uint32Array, colors: Uint8Array, background: Float32Array, track: Float32Array): void;
  /** Lists are empty or have an entry for every part; `icons` counts from 1 in `names`. Before `cluster_overlay`. */
  style_overlay(id: string, counts: Uint32Array, colors: Uint8Array, widths: Float32Array, icons: Uint8Array, names: string[], ink: Float32Array, inks: Uint8Array): void;
  set_picture(id: string, bbox: Float64Array, minZoom: number, maxZoom: number, opacity: number, order: number, night: boolean, poles: Float32Array, side: number, detail: Float64Array, fade: Float64Array, fresh: boolean): void;
  /** NaN: no divider. */
  set_compare(at: number): void;
  remove_picture(id: string): void;
  expire_picture(id: string): void;
  /** z, x, y, … */
  picture_wanted(id: string): Uint32Array;
  /** Empty `rgba`: nothing here. */
  picture_ready(id: string, z: number, x: number, y: number, rgba: Uint8Array): void;
  set_overlay_opacity(id: string, opacity: number): void;
  /** `bounds`: west, south, east, north. An empty `color` is that of the theme. */
  set_wind(bounds: Float64Array, columns: number, rows: number, east: Float32Array, north: Float32Array, color: Float32Array, density: number, ms: number): void;
  remove_wind(): void;
  /** `ends`: where every line ends in `coords`. An empty `outlineColor`: none. */
  set_flows(id: string, coords: Float64Array, ends: Uint32Array, arc: boolean, height: number, widths: Float32Array, colors: Uint8Array, speeds: Float32Array, outlineColor: Float32Array, outline: number, order: number): void;
  /** `cells`: indexes with a space between them. */
  set_hexes(id: string, cells: string, colors: Uint8Array, heights: Float32Array, outlineColor: Float32Array, outline: number, order: number): void;
  /** Points are `coords` or, if there are any, the middles of `cells`. */
  set_heat(id: string, coords: Float64Array, cells: string, weights: Float32Array, radius: number, ramp: Float32Array, order: number): void;
  /** `times` count from any start; the other lists have an entry for every point. */
  set_moments(id: string, coords: Float64Array, times: Float32Array, widths: Float32Array, flares: Float32Array, colors: Uint8Array, order: number): void;
  /** Three corners of every triangle; `heights` for every corner, `colors` for every triangle. */
  set_solids(id: string, coords: Float64Array, heights: Float32Array, colors: Uint8Array, order: number): void;
  show_moment(id: string, at: number, flare: number, rest: number): void;
  remove_thematic(id: string): void;
  set_thematic_opacity(id: string, opacity: number): void;
  /** Like `query_overlays`: kind 3 is a flow, 4 a cell. */
  query_thematic(x: number, y: number, radius: number): unknown[];
  /** id, kind, count, index (-1: a group made by the engine), zoom (-1: none), lng, lat, west, south, east, north, points of a ring for every hit. */
  query_overlays(x: number, y: number, radius: number): unknown[];
  set_opacity(group: string, opacity: number): void;
  set_class_opacity(names: string[], opacity: number): void;
  set_palette(light: boolean, names: string[], parts: Uint8Array, colors: Uint32Array): void;
  query(x: number, y: number, radius: number): unknown[];
  labels(): string[];
  set_sky(on: boolean, haze: boolean, stars: boolean): void;
  /** After `set_sky`, like `set_sun`. */
  set_stars(bytes: Uint8Array): void;
  /** Seconds since 1970; without `lit` the light is even. */
  set_sun(time: number, lit: boolean): void;
  /** Of another body: NaN for the place is an even light, NaN for the time (seconds since 1970) a sky without stars. */
  set_sun_vector(body: string, lng: number, lat: number, time: number): void;
  set_relief_shadows(on: boolean): void;
  /** Diameter in degrees, lit share 0..1, metres or NaN. */
  set_body_in_sky(id: string, lng: number, lat: number, size: number, phase: number, distance: number): void;
  remove_body_in_sky(id: string): void;
  /** `earth` or `moon`, seconds since 1970, what is covered; `''` takes it away. */
  set_neighbour(world: string, time: number, top: number, right: number, bottom: number, left: number): void;
  /** False: the pixels are not a picture of a world. */
  set_neighbour_picture(side: number, rgba: Uint8Array): boolean;
  /** x, y, radius, 1 to scale, 0 the Earth or 1 the Moon; empty: none is seen. */
  neighbour(): Float64Array;
  /** x, y, radius, nearness, longitude, latitude, bearing, 1 without a Sun; empty beside a plane. */
  globe(): Float64Array;
  /** The same of the world of this map, for the way to the other one. */
  set_own_picture(side: number, rgba: Uint8Array): boolean;
  /** The globe of the other map as it is drawn there, a square with a margin of 1 / 50 of its radius. */
  set_arrival(side: number, rgba: Uint8Array): boolean;
  /** How much of that is seen on the ball, 0..1. */
  show_arrival(part: number): void;
  passage_depth(from: Float64Array): number;
  /** Puts everything at a part of the way, 0..1, to where the other globe will be. */
  passage(from: Float64Array, to: Float64Array, s: number): void;
  leave_passage(from: Float64Array): void;
  /** Longitude, latitude and metres over the ground for every point; `k` is the part of the way, 0..1. */
  fly_over(path: Float64Array, k: number): void;
  flight_time(path: Float64Array): number;
  /** The camera where it begins; empty on the Earth. */
  flight_start(path: Float64Array): Float64Array;
  /** Seen with a Sun. */
  set_shadows(on: boolean): void;
  /** Ten numbers and four bytes for each, see `flyers.rs`. */
  set_satellites(numbers: Float64Array, colors: Uint8Array): void;
  /** Eight numbers and four bytes for each. */
  set_aircraft(numbers: Float64Array, colors: Uint8Array): void;
  /** Seven numbers for each, -1 for a course or heading that is not known. */
  set_ships(numbers: Float64Array, colors: Uint8Array): void;
  /** Kind 0 satellite, 1 aircraft, 2 ship, 255 none. */
  choose_flyer(kind: number, key: number): void;
  renew_flyers(): void;
  /** Kind and key of each. */
  flyers_at(x: number, y: number, radius: number): Uint32Array;
  /** Longitude, latitude, metres, m/s; empty when not known. */
  flyer(kind: number, key: number): Float64Array;
  set_selected(ids: string[]): void;
  /** Decimetres and `0xRRGGBB`; empty: the colours of the style. */
  set_height_colors(from: Uint32Array, colors: Uint32Array, unknown: number): void;
  set_spin(speed: number): void;
  /** 0 after any other movement of the camera. */
  spin(): number;
  set_background(on: boolean): void;
  ambient(): boolean;
  /** Something else than the background needs the next frame. */
  changing(): boolean;
  /** 0 performance, 1 balanced, 2 ultra. */
  set_profile(p: number): void;
  tile_count(): number;
  gpu_bytes(): number;
}

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  Map: {
    create(canvas: HTMLCanvasElement, width: number, height: number, ratio: number, bbox: Float64Array, minZoom: number, maxZoom: number, lost: (message: string) => void, samples: number): Promise<Engine>;
  };
}

export type Backend = 'webgpu' | 'webgl2';

async function load(backend: Backend): Promise<Glue> {
  // Literal paths, so that bundlers find and copy the files. The casts keep
  // the types independent of the generated code.
  if (backend === 'webgpu') {
    const glue = (await import('./wasm/webgpu.js' as string)) as Glue;
    await glue.default({ module_or_path: new URL('./wasm/webgpu_bg.wasm', import.meta.url) });
    return glue;
  }
  const glue = (await import('./wasm/webgl.js' as string)) as Glue;
  await glue.default({ module_or_path: new URL('./wasm/webgl_bg.wasm', import.meta.url) });
  return glue;
}

async function hasWebGpu(): Promise<boolean> {
  // The object may exist without any adapter behind it.
  const gpu = (navigator as { gpu?: { requestAdapter(): Promise<unknown> } }).gpu;
  try {
    return !!(await gpu?.requestAdapter());
  } catch {
    return false;
  }
}

const loaded = new Map<Backend, Promise<Glue>>();

export async function choose(wish: MapOptions['backend']): Promise<Backend[]> {
  if (wish === 'webgpu' || wish === 'webgl2') return [wish];
  return (await hasWebGpu()) ? ['webgpu', 'webgl2'] : ['webgl2'];
}

/** The engine of a backend; downloaded and compiled once. */
function glueOf(backend: Backend): Promise<Glue> {
  let glue = loaded.get(backend);
  if (!glue) {
    glue = load(backend);
    loaded.set(backend, glue);
    // A failed download may be tried again later.
    glue.catch(() => loaded.delete(backend));
  }
  return glue;
}

/**
 * Downloads and compiles the engine ahead, for a page that has to ask for something else before it can create the map. Reports
 * nothing: `createMap` does.
 */
export async function warmUp(backend?: MapOptions['backend']): Promise<void> {
  const [first] = await choose(backend);
  await glueOf(first!).catch(() => {});
}

export async function createEngine(
  backend: Backend,
  canvas: HTMLCanvasElement,
  size: { width: number; height: number; ratio: number },
  data: { bbox: readonly number[]; min_zoom: number; max_zoom: number },
  lost: (message: string) => void,
  samples: number,
): Promise<Engine> {
  const { Map: M } = await glueOf(backend);
  return M.create(canvas, size.width, size.height, size.ratio, Float64Array.from(data.bbox), data.min_zoom, data.max_zoom, lost, samples);
}

/** Far outside any screen, like the engine's own answer for places out of sight. */
const NOWHERE = -1e6;

/**
 * Takes the place of an engine whose GPU was lost. A failed wasm call can
 * leave the engine locked, while the application may go on calling the map.
 * Remembers where the camera should be when the new engine is ready.
 */
export function standIn(camera: number[]): Engine {
  const at = () => Float64Array.from(camera);
  const go = (...c: number[]) => void (camera = c.slice(0, 5));
  const nothing = () => {};
  const known: Partial<Engine> = {
    camera: at,
    target: at,
    jump: go,
    ease: go,
    fly: go,
    fit: at,
    project: () => Float64Array.of(NOWHERE, NOWHERE),
    unproject: () => Float64Array.from(camera.slice(0, 2)),
    wanted: () => new Uint32Array(),
    picture_wanted: () => new Uint32Array(),
    query: () => [],
    query_overlays: () => [],
    flyers_at: () => new Uint32Array(),
    flyer: () => new Float64Array(),
    query_thematic: () => [],
    labels: () => [],
    neighbour: () => new Float64Array(),
    globe: () => new Float64Array(),
    passage_depth: () => 0,
    set_neighbour_picture: () => true,
    set_own_picture: () => true,
    set_arrival: () => true,
    needs_frame: () => false,
    moving: () => false,
    // Nobody can take the camera now; a show goes on with the next engine.
    guided: () => true,
    travel_time: () => 1000,
    idle: () => false,
    complete: () => false,
    frame: () => false,
    elevation: () => NaN,
    body_frame: () => 0,
    spin: () => 0,
    ambient: () => false,
    changing: () => false,
    tile_count: () => 0,
    gpu_bytes: () => 0,
  };
  return new Proxy(known as Engine, { get: (o, k) => (o as unknown as Record<PropertyKey, unknown>)[k] ?? nothing });
}
