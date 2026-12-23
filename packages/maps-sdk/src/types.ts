/** Longitude and latitude in degrees. */
export type LngLat = [number, number];
/** West, south, east, north in degrees. */
export type Bounds = [number, number, number, number];
export type Theme = 'dark' | 'light';
export type Language = 'kk' | 'ru' | 'en';
export type Projection = 'mercator' | 'globe';
export type LayerGroup = 'poi' | 'buildings' | 'labels' | 'transit' | 'landcover';

/** Space in CSS pixels covered by panels: the map centre moves out of it. */
export interface Padding {
  top?: number;
  right?: number;
  bottom?: number;
  left?: number;
}

export interface Camera {
  center: LngLat;
  /** 0..22; a tile is 512 CSS pixels wide at its own zoom. */
  zoom: number;
  /** Degrees clockwise from north. */
  bearing: number;
  /** Degrees from straight down, 0..70. */
  pitch: number;
}

/** An entry of `GET /api/v1/datasets`. */
export interface DatasetInfo {
  id: string;
  version: string;
  names?: Partial<Record<Language, string>>;
  bbox: Bounds;
  min_zoom: number;
  max_zoom: number;
  attribution?: { text: string; url: string }[];
  capabilities?: string[];
  /** Heights of the ground, if the dataset has them. */
  terrain?: { max_zoom: number; bbox: Bounds } | null;
}

/** Ways to show heights. All of them are off at first and do nothing without `dataset.terrain`. */
export interface Relief {
  /** Shaded slopes. */
  shading: boolean;
  /** Lines of equal height, from zoom 9. */
  contours: boolean;
  /** Mountains rise when the map is tilted, from zoom 7. Not on the globe. */
  surface: boolean;
}

export interface MapOptions {
  container: HTMLElement;
  /** Origin of Jafari Maps Server, for example `https://maps.example.kz` or `''` for the same origin. */
  baseUrl: string;
  dataset: DatasetInfo;
  apiKey?: string;
  center?: LngLat;
  zoom?: number;
  bearing?: number;
  pitch?: number;
  theme?: Theme;
  language?: Language;
  /** False turns off gestures and the keyboard. Default true. */
  interactive?: boolean;
  /** Default: the `prefers-reduced-motion` setting of the user. */
  reducedMotion?: boolean;
  /**
   * Shows the credits of the data on the map. Default true. The licence of the data (ODbL) requires them:
   * turn this off only if the page shows `dataset.attribution` next to the map itself.
   */
  attribution?: boolean;
  /** Default `auto`: WebGPU where the browser has it, otherwise WebGL 2. */
  backend?: 'auto' | 'webgpu' | 'webgl2';
}

export interface PickedFeature {
  /** `n|w|r|o` + number. */
  id: string;
  /** Class name from the GeoFormat schema, for example `cafe`. */
  class: string;
  name: string;
  /** Lower-case layer name: `poi`, `building`, `road`, `place`, … */
  layer: string;
  position: LngLat;
}

interface OverlayBase {
  /** `#rgb`, `#rrggbb`, `#rrggbbaa`. */
  color: string;
  /** 0..1, default 1. */
  opacity?: number;
  /** Larger is above. Default 0. */
  order?: number;
  outline?: { color: string; width: number };
}
export interface LineOverlay extends OverlayBase {
  type: 'line';
  coordinates: LngLat[] | LngLat[][];
  /** CSS pixels, default 4. */
  width?: number;
}
export interface FillOverlay extends OverlayBase {
  type: 'fill';
  /** A polygon: the outer ring, then holes; or a list of polygons. */
  coordinates: LngLat[][] | LngLat[][][];
}
export interface PointsOverlay extends OverlayBase {
  type: 'points';
  coordinates: LngLat[];
  /** Diameter in CSS pixels, default 10. */
  width?: number;
}
export type Overlay = LineOverlay | FillOverlay | PointsOverlay;

export interface MarkerOptions {
  position: LngLat;
  element: HTMLElement;
  anchor?: 'center' | 'bottom';
  draggable?: boolean;
  onDragEnd?(position: LngLat): void;
}
export interface Marker {
  setPosition(p: LngLat): void;
  position(): LngLat;
  readonly element: HTMLElement;
  remove(): void;
}

export interface MapPointerEvent {
  lngLat: LngLat;
  /** CSS pixels from the top left corner of the container. */
  point: [number, number];
  /** What is under the pointer, topmost first. */
  features: PickedFeature[];
  originalEvent: Event;
}

export interface MapEvents {
  /** The first complete picture has been drawn. */
  load: void;
  /** Nothing moves and no tiles are pending. */
  idle: void;
  move: Camera;
  moveend: Camera;
  click: MapPointerEvent;
  dblclick: MapPointerEvent;
  contextmenu: MapPointerEvent;
  /** The pointer rests on another feature; `null` when it leaves. Mouse only. */
  hover: PickedFeature | null;
  error: MapError;
}

export interface MapError {
  code: 'tile' | 'network' | 'unauthorized' | 'gpu' | 'unsupported';
  message: string;
}

export interface MapStats {
  /** Frames drawn during the last second; 0 when nothing changes. */
  fps: number;
  /** Mean CPU time of recent frames, milliseconds. */
  frameMs: number;
  tiles: number;
  /** Bytes in GPU buffers and textures owned by the engine. */
  gpuMemory: number;
  /** `webgpu` or `webgl2`. */
  backend: string;
}

export interface JafariMap {
  camera(): Camera;
  /** An animation or a gesture is moving the map: `camera()` is not where it will stop. */
  isMoving(): boolean;
  jumpTo(c: Partial<Camera>): void;
  easeTo(c: Partial<Camera>, ms?: number): void;
  flyTo(c: Partial<Camera>): void;
  fitBounds(b: Bounds, o?: { padding?: number | Padding; maxZoom?: number }): void;
  setPadding(p: Padding): void;
  project(p: LngLat): [number, number];
  unproject(p: [number, number]): LngLat;
  queryFeatures(point: [number, number], radius?: number): PickedFeature[];
  setTheme(t: Theme): void;
  setLanguage(l: Language): void;
  setGroupVisible(group: LayerGroup, on: boolean): void;
  setBuildings3d(on: boolean): void;
  setProjection(p: Projection): void;
  setRelief(r: Partial<Relief>): void;
  relief(): Relief;
  /**
   * Metres above sea level from the tiles loaded for the relief; `null` where nothing is loaded or known.
   * The data is a surface model: roofs and tree tops count as ground.
   */
  elevation(p: LngLat): number | null;
  setOverlay(id: string, o: Overlay | null): void;
  addMarker(o: MarkerOptions): Marker;
  /** Returns a function that removes the listener. */
  on<E extends keyof MapEvents>(e: E, f: (v: MapEvents[E]) => void): () => void;
  stats(): MapStats;
  resize(): void;
  destroy(): void;
}
