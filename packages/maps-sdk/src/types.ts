import type { ClassName, OverlayIcon } from './names.js';
import type { PaletteName } from './palette.js';

/** Longitude and latitude in degrees. */
export type LngLat = [number, number];
/** West, south, east, north in degrees. */
export type Bounds = [number, number, number, number];
export type Theme = 'dark' | 'light';
export type Language = 'kk' | 'ru' | 'en';
export type Projection = 'mercator' | 'globe';
/** Looks of the whole map: colours and what is switched on with them, see `setStyle`. */
export type MapStyle = 'midnight' | 'light' | 'satellite' | 'tactical' | 'terrain' | 'mono';
/** What the device may be asked for: an upper bound, not a promise. */
export type Profile = 'performance' | 'balanced' | 'ultra';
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
/**
 * Files of a body other than the Earth lie in up to three frames, each a Mercator square of its own: `main` with north up, and two where a
 * pole is in the middle. The map changes between them by itself; everything it takes and tells has true coordinates.
 */
export type FrameName = 'main' | 'north' | 'south';

export interface DatasetInfo {
  id: string;
  version: string;
  names?: Partial<Record<Language, string>>;
  bbox: Bounds;
  min_zoom: number;
  max_zoom: number;
  attribution?: { text: string; url: string }[];
  capabilities?: string[];
  /** Kinds of routes the dataset has. */
  profiles?: string[];
  /** Heights of the ground, if the dataset has them. */
  terrain?: {
    max_zoom: number;
    bbox: Bounds;
    frames?: readonly FrameName[];
    /** Of another body: the poles may have deeper files than `main`. A frame that is not here has `max_zoom`. */
    max_zooms?: Partial<Record<FrameName, number>>;
  } | null;
  /** What the dataset is of, if not of the Earth: a sphere of `radius` metres. */
  body?: { id: string; radius: number } | null;
  /** Of another body: the frames that have tiles. */
  frames?: readonly FrameName[];
  /** The map of the world: the overview and all installed countries as one dataset. */
  composite?: boolean;
  /** What to show of a country on both sides of the 180th meridian, for `fitBounds`: east is more than 180. */
  frame?: Bounds;
}

/** Ways to show heights. All of them are off at first and do nothing without `dataset.terrain`. */
export interface Relief {
  /** Shaded slopes. */
  shading: boolean;
  /** Lines of equal height, from zoom 9. */
  contours: boolean;
  /** Mountains rise when the map is tilted, from zoom 7. On the globe only those of other bodies than the Earth. */
  surface: boolean;
  /**
   * How many times higher the raised mountains are, 1..3. Default 1. Buildings keep their height, `elevation` tells the true one: an
   * application that sets this says so.
   */
  exaggeration?: number;
  /**
   * Colours for how steep the ground is, from zoom 7.5: `SLOPE_CLASSES`. Counted from the heights of the dataset, true whatever
   * `exaggeration` is. On a small map each height is an average of much ground, so slopes look gentler than they are.
   */
  slopes?: boolean;
}

/** All of it is off at first. */
export interface Atmosphere {
  /**
   * The stars behind the globe, where they stand at the time of the Sun, otherwise now. From the USNO Bright Star Catalog (N. Zacharias
   * et al. 2022, CC BY 4.0): an application that shows them names it.
   */
  stars: boolean;
  /** Air around the globe and at its edge instead of the usual glow. */
  haze: boolean;
  /**
   * `off`: the light of the map; a date from 1900 to 2099: the Sun stands where it was then; `now`: it follows the clock, once a minute.
   * With a Sun the map is dark where it is down, on the plane as well. Labels, markers and overlays are not.
   */
  sun: 'off' | 'now' | Date;
  /**
   * Buildings throw shadows from where the Sun is and are lit by it, from zoom 14.2 on a tilted map. Needs a Sun: with `sun: 'off'` nothing
   * changes. When it is lower than 3° there are none, below 8° they are faint. With `performance` there are none.
   */
  shadows: boolean;
}

/** For `setBuildingColors`. */
export interface BuildingColors {
  /** Metres and the colour from there up to the next step, ascending, 1..16 of them. */
  steps: readonly { from: number; color: string }[];
  /**
   * Of buildings without a height in the data. The map draws them 6.5 m high. A height counted from storeys, 3 m each, is known: tiles do
   * not tell it from a measured one.
   */
  unknown: string;
}

/** Where the Sun is, `sunAt`. Degrees. */
export interface SunPosition {
  /** The place that has it overhead. */
  subsolar: LngLat;
  /** Above the horizon. */
  elevation(p: LngLat): number;
  /** Clockwise from north. */
  azimuth(p: LngLat): number;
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
  /** Goes before `theme`, see `setStyle`. */
  style?: MapStyle;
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
  /** Colours instead of those of the themes, see `setPalette`. */
  palette?: Partial<Record<Theme, Palette>>;
  /**
   * Default `auto`: sharpness and memory follow the device, and the map becomes less sharp while the GPU cannot keep up.
   * `high` never does that; `low` starts at one pixel per CSS pixel with little memory.
   */
  quality?: Quality;
  /** Default `balanced`, see `setProfile`. Together with `quality` it is a `TypeError`. */
  profile?: Profile;
}

export type Quality = 'auto' | 'high' | 'low';

/** `color` is the area or the line itself, `outline` its edge, `label` its text and icon. */
export type PaletteEntry = string | { color?: string; outline?: string; label?: string };
/** Colours by name: classes of the map (`forest`, `motorway`, `building`, `cafe`), `halo` of labels, `sky`, …; `#rgb` or `#rrggbb`. */
export type Palette = { [name in PaletteName]?: PaletteEntry };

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
  /** One for every line instead of `color`. */
  colors?: readonly string[];
}
export interface FillOverlay extends OverlayBase {
  type: 'fill';
  /** A polygon: the outer ring, then holes; or a list of polygons. */
  coordinates: LngLat[][] | LngLat[][][];
  /** One for every polygon instead of `color`; the outline stays common. */
  colors?: readonly string[];
}
export interface PointsOverlay extends OverlayBase {
  type: 'points';
  coordinates: LngLat[];
  /** Diameter in CSS pixels, default 10, with `icons` 22. */
  width?: number;
  /**
   * The lists below have one entry for every point; another length is a `TypeError`.
   *
   * Ready groups: 1 is a plain point, more is a disc with this number, drawn like the groups that `cluster` makes and at least as
   * large as the number needs.
   */
  counts?: readonly number[];
  colors?: readonly string[];
  /** Diameters, for example by magnitude. */
  widths?: readonly number[];
  /**
   * Signs inside the points: `OVERLAY_ICONS` or names of classes (`cafe`). `''` and unknown names are points without a sign, so are
   * points under 12 pixels. Points with a sign lie above the labels of the map.
   */
  icons?: readonly (OverlayIcon | ClassName | (string & {}))[];
  /** Colour of numbers and signs, default white. */
  textColor?: string;
  /**
   * One for every point instead of `textColor`. A ring made of points alone (see `rings`) keeps `textColor`: its number lies on the
   * background of the rings.
   */
  textColors?: readonly string[];
  /**
   * Names beside the points, `''` for none. The map places them: its own names step aside, and where two of these do not fit, the
   * one earlier in the list stays. A click on a name hits its point in `queryOverlays`. Points in a group have no name.
   */
  labels?: readonly string[];
  /** Default: the colour of the names of the map. */
  labelColor?: string;
  /** Crowded points become one disc with their number, which falls apart as the map comes closer. */
  cluster?: boolean | ClusterOptions;
  /**
   * Ready groups (`counts` above 1) as rings that show what they are made of. `counts` are full numbers, the map shortens them:
   * `539K`; `widths` are outer diameters, `textColor` colours the number, the outline is not used. Rings never lie on each other:
   * when the view brings them together, the larger one takes the other in. Another `setOverlay` with the same id moves the old rings
   * into the new ones. Not together with `cluster`.
   */
  rings?: RingOptions;
}
export interface RingPart {
  /** Number in `RingOptions.colors`. */
  color: number;
  count: number;
}
export interface RingOptions {
  /**
   * One list for every point, clockwise from the top. What lacks to its `counts` stays track.
   *
   * A point with the count 1 is drawn as without `rings`. With one part `{ color, count: 1 }` it also gives way: a ring that comes to lie on
   * it takes it in, and such points that lie on each other become a ring. With an empty list it stays wherever it is.
   */
  parts: readonly (readonly RingPart[])[];
  /** Up to 255, `#rrggbbaa` is possible. */
  colors: readonly string[];
  /** Below the number. */
  background: string;
  /** Below the parts and between them. */
  track: string;
}
export interface ClusterOptions {
  /** CSS pixels around a point that its group takes in, 1..512, default 48. */
  radius?: number;
  /** Above this zoom every point is alone, 0..22, default 16. */
  maxZoom?: number;
  /** Smaller groups stay points, 2..1000, default 2. */
  minPoints?: number;
  /** Colour of the number, default `textColor` of the overlay. The disc has the colour and the outline of the overlay. */
  textColor?: string;
}
/** Light that runs along lines, from the first point to the last. At rest and with `performance` arrows show the way instead. */
export interface FlowOverlay extends OverlayBase {
  type: 'flows';
  /** At most 10 000 lines and 200 000 points. */
  coordinates: LngLat[][];
  /** Every part of a line is the shortest way on the globe, raised over the ground. Default false: the lines lie on the ground. */
  arc?: boolean;
  /** Of an arc, as a share of its length, 0..1, default 0.2. */
  height?: number;
  /** The lists have one entry for every line. CSS pixels up to 64, default 3. */
  widths?: readonly number[];
  colors?: readonly string[];
  /** CSS pixels a second up to 1000, default 40; 0 stands still. */
  speed?: number;
  /** One for every line instead of `speed`, for example by weight. */
  speeds?: readonly number[];
}
export interface HexOverlay extends OverlayBase {
  type: 'hexes';
  /** Indexes of H3, hexadecimal, at most 20 000; of any resolutions. */
  cells: readonly string[];
  /** One for every cell. */
  colors: readonly string[];
  /** Metres; without them the cells are flat. Columns are seen when the map is tilted or a globe; `performance` shows them flat, `balanced` up to 5000. */
  heights?: readonly number[];
}
/**
 * How close together points are. The hottest colour is the densest place of the window, so colours cannot be compared between two views;
 * they are computed again when the map comes to rest.
 */
export interface HeatOverlay {
  type: 'heat';
  /** At most 200 000. */
  coordinates?: LngLat[];
  /** Instead of `coordinates`: the middles of cells of H3, as `/analytics/hexes` answers them. */
  cells?: readonly string[];
  /** Not negative, one for every point. */
  weights?: readonly number[];
  /** CSS pixels, 1..512, default 30. */
  radius?: number;
  /** From the coldest to the hottest, 2..16 colours. */
  ramp: readonly string[];
  opacity?: number;
  order?: number;
}
/**
 * Events in the order of time, of the last ones on top. `setOverlayTime` says what has happened by now; before that all of them are there.
 * The moment may change with every frame: it costs the same for ten events and for tens of thousands. `queryOverlays` does not find them.
 */
export interface EventsOverlay {
  type: 'events';
  /** At most 200 000. */
  coordinates: LngLat[];
  /** When each of them happened, milliseconds since 1970. */
  times: readonly number[];
  color: string;
  colors?: readonly string[];
  /** Diameter, CSS pixels, default 6. */
  width?: number;
  widths?: readonly number[];
  /** Radius of the wave that goes out when it happens, CSS pixels; 0, the default: it only appears. */
  waves?: readonly number[];
  opacity?: number;
  order?: number;
}
/**
 * A body of triangles that stands on the ground, such as a planned building. It stands level on the highest ground under it, and what is at
 * the height 0 follows the slope. Seen from outside the corners go against the clock. `queryOverlays` does not find it.
 */
export interface SolidOverlay {
  type: 'solid';
  /** Three corners of every triangle, at most 200 000 triangles. */
  coordinates: readonly LngLat[];
  /** Metres above the ground, one for every corner. */
  heights: readonly number[];
  color: string;
  /** One for every triangle. */
  colors?: readonly string[];
  opacity?: number;
  order?: number;
}
export type Overlay = LineOverlay | FillOverlay | PointsOverlay | FlowOverlay | HexOverlay | HeatOverlay | EventsOverlay | SolidOverlay;

/** Metres a second to the east and to the north, row by row from the north; `NaN`: no data. */
export interface WindField {
  bounds: Bounds;
  columns: number;
  rows: number;
  east: Float32Array;
  north: Float32Array;
}

/** One stop of the camera; what is left out stays as it is. */
export interface Shot {
  center?: LngLat;
  zoom?: number;
  bearing?: number;
  pitch?: number;
  /** Of the way here, up to an hour; without it as long as the way needs, 0.6 to 9 s. 0: at once. */
  ms?: number;
  /** Milliseconds to stay, up to an hour. Default 0, with `orbit` 80 for a degree. */
  hold?: number;
  /** Where the Sun of `setAtmosphere` comes to on the way here. Within a day it moves there, to another day it changes at once. */
  sun?: Date;
  /** Degrees to turn around the centre while it stays, clockwise. */
  orbit?: number;
}
export interface Playback {
  /** `stopped`: by `stop`, a gesture, any other call that moves the camera, or another show. */
  done: Promise<'finished' | 'stopped'>;
  /** The camera, and the Sun of the last shot, stay where they are. */
  stop(): void;
  /** The camera stands and no frames are drawn; a gesture still ends the show. */
  pause(on: boolean): void;
}

/** Where the Sun stands over another body, from an ephemeris. */
export interface SunVector {
  /** The place that has it overhead. */
  subsolar: LngLat;
  /** The place that has the Earth overhead. Not used by the light: see `setBodyInSky`. */
  earth?: LngLat;
  /** Turns the stars of `setAtmosphere({ stars: true })`; without it, and over a body whose axis the map does not know, there are none. */
  time?: Date;
}

/** Another body on the sky of this one, for the centre of this one. */
export interface BodyInSky {
  id: string;
  /** The place that has it overhead. */
  subpoint: LngLat;
  /** Its diameter, degrees. */
  angularSize: number;
  /** Lit share of its disc, 0..1. The lit side is towards the Sun of `setSunVector`. */
  phase: number;
  /** Metres between the centres. With it the body stands a little lower or higher from place to place, as it does. */
  distance?: number;
  /** Not used yet: the disc has one colour and no details. */
  picture?: string;
}

export interface Waypoint {
  position: LngLat;
  /** Metres over the ground under the camera. */
  altitude: number;
}

/** A map that goes by the clock of whoever films it. */
export interface Recording {
  /**
   * Draws the map as it is `ms` after the start of the recording and calls `take` with it at once: the browser keeps the picture of the
   * canvas only until `take` returns. Waits for the tiles of this frame, at most `wait` ms of real time (default 4000), so a slow computer
   * makes the same film as a fast one, only for longer. `whole`: nothing was missing. One frame at a time, the time never goes back.
   */
  frame(ms: number, take: (canvas: HTMLCanvasElement) => void, wait?: number): Promise<{ whole: boolean }>;
  /** The map is as large as its container again and goes by its own clock. */
  stop(): void;
}

/**
 * Pictures in tiles of the Mercator world (z/x/y as everywhere, 256 pixels), PNG, JPEG or WebP, from the server of the map. They lie
 * above land, water and shaded slopes, and below roads, borders, buildings, labels and every overlay.
 */
/** Pictures of the ground of a body with frames. */
export interface PlanetLayer {
  /** Address of a tile, relative to `baseUrl` or absolute, on the same origin. 204 and 404: nothing here. */
  url(frame: FrameName, z: number, x: number, y: number): string;
  /** Zooms of the files; a frame that is not here has none. Polar files are whole down to zoom 4 and then go 30° from the pole. */
  frames: Partial<Record<FrameName, { min_zoom: number; max_zoom: number }>>;
  /** 0..1, default 1. */
  opacity?: number;
  /** Among pictures: larger is above. Default 0. */
  order?: number;
}

export interface ImageOverlay {
  /** Address of a tile, relative to `baseUrl` or absolute. Another origin than that of `baseUrl` is refused. 204 and 404: nothing here. */
  url(z: number, x: number, y: number): string;
  /** Zooms of the tiles, 0..22. Deeper the last one is stretched; the layer hides when the map is two zooms above the first one. */
  minZoom: number;
  maxZoom: number;
  /** Nothing is asked for or drawn outside. */
  bounds: Bounds;
  /** A part of `bounds` that has deeper tiles, down to its own `maxZoom`. Around it, and where it has nothing, the last tiles of the rest are stretched. */
  detail?: { bounds: Bounds; maxZoom: number } | null;
  /** 0..1, default 1. */
  opacity?: number;
  /**
   * Two zooms of the map: at the first the layer is not there, at the second it is whole, and in between it comes in evenly. The second may
   * be the smaller one. It is part of the frame, so it never lags behind a fast zoom. The tiles of zooms 0 to 2 of a layer that is there from
   * afar are loaded in advance and kept, at most 21 of them, 5.5 MB.
   */
  fade?: readonly [none: number, all: number] | null;
  /** Among pictures: larger is above. Default 0. */
  order?: number;
  /**
   * `night`: lights. They are added to the map where the Sun of `setAtmosphere` is down; what is dark in the picture adds nothing. Without
   * a Sun they are neither shown nor asked for. Default `always`.
   */
  light?: 'always' | 'night';
  /**
   * The Mercator world ends at 85°. On the globe the colours of its edge go over into these, `#rrggbbaa`, at the north and the south pole;
   * without them the ground is seen there. With `light: 'night'` pale colours shine as well. Only for a layer of the whole world. Default `null`.
   */
  poles?: readonly [north: string, south: string] | null;
  /** Of the divider that `setCompare` puts on the map; without one the layer is on the whole map. Default `both`. */
  side?: 'both' | 'left' | 'right';
}

/** A part of an overlay on the screen. */
/** Mean elements of an orbit as catalogues publish them, degrees. */
export interface SatelliteOrbit {
  /** A whole number of your own, such as that of the catalogue. */
  key: number;
  /** Seconds since 1970. */
  epoch: number;
  /** Revolutions a day. */
  motion: number;
  eccentricity: number;
  inclination: number;
  node: number;
  perigee: number;
  anomaly: number;
  /** B*. */
  drag: number;
  color: string;
  large?: boolean;
}

export interface AircraftFix {
  key: number;
  /** When it was heard, seconds since 1970. */
  time: number;
  position: LngLat;
  /** Metres. */
  altitude: number;
  /** m/s over the ground. */
  speed: number;
  /** Degrees from the north, clockwise. */
  course: number;
  /** m/s up. */
  climb: number;
  color: string;
}

export interface ShipFix {
  /** A whole number of your own, such as the MMSI. */
  key: number;
  /** When it was heard, seconds since 1970. */
  time: number;
  position: LngLat;
  /** m/s. */
  speed: number;
  /** Degrees from the north, clockwise; `null` is not known, and then it stays where it is. */
  course: number | null;
  /** Where the bow is; `null`: it is taken for the course, and without both the ship is a dot. */
  heading: number | null;
  color: string;
}

export interface FlyerRef {
  kind: 'satellite' | 'aircraft' | 'ship';
  key: number;
}

export interface FlyerPlace {
  position: LngLat;
  /** Metres. */
  altitude: number;
  /** m/s over the ground below it. */
  speed: number;
}

export interface OverlayHit {
  /** Id given to `setOverlay`. */
  overlay: string;
  type: 'point' | 'cluster' | 'line' | 'area' | 'flow' | 'hex';
  /** Number of the point, the line or the polygon in `coordinates`; also for a ready group of `counts`. `null` for a group that `cluster` made. */
  index: number | null;
  /** Points in a group; otherwise 1. */
  count: number;
  /** Of a ring: numbers of all points in it, `index` and those it has taken in, lone ones too. Otherwise empty. */
  members: readonly number[];
  /** Of the point or the group; the nearest place of the line; the asked place in the area. */
  position: LngLat;
  /** Box around the points, the line or the polygon, for `fitBounds`. A ready group knows only its own place, a ring also those of its `members`. */
  bounds: Bounds;
  /** Zoom at which a group made by `cluster` falls apart, otherwise `null`. */
  zoom: number | null;
}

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
  /** The pointer is on another world: the ball of `setNeighbour`, or the same body on the sky of `setBodyInSky`. `features` is empty then. */
  body?: WorldId;
  originalEvent: Event;
}

/** Worlds that can be seen from each other. */
export type WorldId = 'earth' | 'moon';

export interface Neighbour {
  id: WorldId;
  /** How the Sun, the Earth and the Moon stand: a date, or ms since 1970, from 1900 to 2099. Default: the moment of the call. */
  time?: Date | number;
  /** CSS pixels at the edges of the map that are covered by panels: the ball stays out of there. */
  padding?: Padding;
}

export interface NeighbourSpot {
  id: WorldId;
  /** CSS pixels from the top left corner of the container. */
  x: number;
  y: number;
  radius: number;
  /** False: the size and the place are not true, only the phase, the side and the light are; say so near the map. True: a body on the sky of `setBodyInSky`. */
  toScale: boolean;
}

export interface TravelOptions {
  /** Of the world to go to. */
  dataset: DatasetInfo;
  /** Where to arrive. The way ends where the whole globe is seen; a nearer camera is flown to right after `done`. */
  camera: Camera;
  /** For the new map. The container, address, key, language, theme, quality and backend are those of this map unless given. */
  options?: Partial<Omit<MapOptions, 'container' | 'dataset' | 'center' | 'zoom' | 'bearing' | 'pitch'>>;
  /** Called once, before the first frame of the new map: layers, projection, the Sun. Its neighbour is this world, unless it is set here. */
  prepare?(map: JafariMap): void;
}

/** A way to another world. */
export interface Passage {
  /** The new map; the old one is destroyed then. `null`: back on the old map. Rejects when the new map cannot be shown, and the old one is back. */
  readonly done: Promise<JafariMap | null>;
  /** The same way back, from any moment before `done`. The Escape key does the same. */
  back(): void;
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
  /** The pointer has come to another world, see `MapPointerEvent.body`; `null` when it leaves. Mouse only. */
  bodyhover: WorldId | null;
  /** Another world is seen at another place; `null`: none is. */
  neighbour: NeighbourSpot | null;
  error: MapError;
}

export interface MapError {
  code: 'tile' | 'network' | 'unauthorized' | 'gpu' | 'unsupported';
  message: string;
}

export interface MapStats {
  /** Frames drawn since the map was created. */
  drawn: number;
  /** Frames drawn during the last second; 0 when nothing changes. */
  fps: number;
  /** Mean CPU time of recent frames, milliseconds. */
  frameMs: number;
  tiles: number;
  /** Bytes in GPU buffers and textures owned by the engine. */
  gpuMemory: number;
  /** `webgpu` or `webgl2`. */
  backend: string;
  /** Pixels per CSS pixel the map is drawn with now; less than the screen has while the GPU cannot keep up. */
  pixelRatio: number;
  /** The background moves (the turning globe, an effect) although nothing else does; `idle` does not wait for it. */
  ambient: boolean;
  /** A film is being recorded: frames come by its clock. */
  recording: boolean;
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
  /** Light or dark, in the usual colours. Ends a style. */
  setTheme(t: Theme): void;
  /**
   * A theme, its colours and what is switched on with them. Colours of `setPalette` lie above it. The relief that a style switches on
   * is on while the style is; `setRelief` keeps its own state below it. `satellite` has labels and lines for a picture of the ground,
   * which the application adds with `setImageOverlay`.
   */
  setStyle(s: MapStyle): void;
  /**
   * `performance`: one pixel per CSS pixel and little memory; `balanced`: as sharp as the device manages; `ultra`: always sharp. Edges
   * are smoothed as the profile at the creation of the map asked.
   */
  setProfile(p: Profile): void;
  setLanguage(l: Language): void;
  setGroupVisible(group: LayerGroup, on: boolean): void;
  /** 0..1; independent of `setGroupVisible`. */
  setGroupOpacity(group: LayerGroup, opacity: number): void;
  /**
   * Replaces colours of the themes; a theme or a name left out keeps the colours of Jafari Maps, `null` brings all of them back.
   * Throws a `TypeError` for an unknown name or a wrong colour, and then changes nothing.
   */
  setPalette(p: Partial<Record<Theme, Palette>> | null): void;
  setBuildings3d(on: boolean): void;
  /**
   * Borders that the data marks as disputed: `solid`, like any other (at the start), or `dashed`.
   * Data sets built before 1.0 carry no such marks and look the same either way.
   */
  setDisputedBorders(style: 'solid' | 'dashed'): void;
  setProjection(p: Projection): void;
  setRelief(r: Partial<Relief>): void;
  relief(): Relief;
  /**
   * Metres above sea level from the tiles loaded for the relief; `null` where nothing is loaded or known.
   * The data is a surface model: roofs and tree tops count as ground.
   */
  elevation(p: LngLat): number | null;
  atmosphere(): Atmosphere;
  /** What is left out stays as it is. A wrong value is a `TypeError` and changes nothing. With `performance` there are no stars and no air. */
  setAtmosphere(a: Partial<Atmosphere>): void;
  /**
   * Turns the globe by itself, degrees a second, to the east as the Earth does. Any other movement of the camera ends it, so does 0. On the
   * plane, with `prefers-reduced-motion` and with `performance` it stands still. While it turns the map is moving, but `idle` comes.
   */
  setSpin(speed: number): void;
  /** The speed of `setSpin`; 0 when something has ended it. */
  spin(): number;
  /**
   * A divider at 0..1 of the width of the map: image overlays with a `side` end at it, on the globe and on raised mountains as well, where
   * it stays a straight line of the screen. The map draws no line and no handle, the application does. `null`: there is none.
   */
  setCompare(at: number | null): void;
  /**
   * Particles that go with the wind; with `prefers-reduced-motion` and with `performance` arrows. Their speed and length follow
   * `WIND_SCALE`. `readField` and `windOf` read the numbers of a forecast. Another field takes the place of the old one in `ms`,
   * default 800. `density` 0.1..3, default 1. Without `color` it suits the theme.
   */
  setWind(f: WindField | null, o?: { color?: string; density?: number; ms?: number }): void;
  /**
   * Satellites where they are at the moment by the clock of the device, at their height over the globe; on a street map over the ground below
   * them. The model SGP4 follows the orbits: with elements of today to a few kilometres, a week later to some tens. One that has come down is
   * left out. `null` or an empty list: none.
   */
  setSatellites(list: readonly SatelliteOrbit[] | null): void;
  /** Aircraft as they were heard; they go on in a straight line for 20 minutes at most. The same `key` again corrects the place smoothly. */
  setAircraft(list: readonly AircraftFix[] | null): void;
  /** Ships on the surface as they were heard; they go on in a straight line for 5 minutes at most. */
  setShips(list: readonly ShipFix[] | null): void;
  /** A ring around it; of a satellite the way of the next revolution, of an aircraft and a ship the places it was heard at since it is on the map. */
  chooseFlyer(f: FlyerRef | null): void;
  /** Satellites, aircraft and ships near a place of the container, the nearest first. */
  queryFlyers(point: [number, number], radius?: number): FlyerRef[];
  /** Where it is now; `null`: it is not on the map. */
  flyer(f: FlyerRef): FlyerPlace | null;
  /**
   * Leads the camera from one shot to the next, the first one from where it is now. A gesture ends the show. While the camera stands no
   * frames are drawn. With `prefers-reduced-motion` places change without a flight and nothing turns. 1..1000 shots; a wrong value is a
   * `TypeError` and nothing moves. `onShot` is called when the camera sets off, with the number of the shot.
   */
  play(shots: readonly Shot[], o?: { loop?: boolean; onShot?(index: number): void }): Playback;
  /**
   * Buildings to stand out, whole, with all their parts; the id of a part stands for its building. Ids are those of `queryFeatures`; an
   * organisation that is mapped as a building shares its id. Other objects are left as they are. `[]`: none. A wrong id is a `TypeError`.
   */
  setSelected(ids: readonly string[]): void;
  /** Colours buildings by their height; `null`: as the style has them. A wrong value is a `TypeError` and changes nothing. */
  setBuildingColors(c: BuildingColors | null): void;
  /**
   * Cameras that will be needed soon, for example the next stops of a show: their tiles are loaded when the present view has all of its own.
   * What is left out is as it is now. Another call forgets the last one; at most 32.
   */
  prepare(cameras: readonly Partial<Camera>[]): void;
  /** Of an overlay of `events`: shows what has happened by `at`, ms since 1970. `flare`: how long the wave of an event goes out, ms of the same time, default an hour. `rest`: opacity of what happened long before, 0..1, default 0.55. */
  setOverlayTime(id: string, at: number, o?: { flare?: number; rest?: number }): void;
  /** The same id again replaces the overlay at once, without a frame in between, and keeps its place among those of the same `order`. */
  setOverlay(id: string, o: Overlay | null): void;
  /**
   * Shows pictures below the overlays; their ids are separate from those of `setOverlay`. Called again with the same addresses it only
   * changes `opacity` and `order`; with other ones the old pictures stay until the new ones are here, at most two seconds.
   */
  setImageOverlay(id: string, o: ImageOverlay | null): void;
  /**
   * Pictures of the ground of another body than the Earth, `null` removes them. Its id is one with those of `setImageOverlay`;
   * `setOverlayOpacity` works too.
   */
  setPlanetLayer(id: string, layer: PlanetLayer | null): void;
  /**
   * The Sun over another body than the Earth: a day and a night with a sharp edge, slopes lit as they are. `null`: an even light. On the
   * Earth nothing happens, its Sun is in `setAtmosphere`.
   */
  setSunVector(v: SunVector | null): void;
  /** Mountains and rims of craters of another body throw shadows, with `setSunVector`. The `performance` profile has none. */
  setReliefShadows(on: boolean): void;
  /** Shows one other body on the sky of this one, for example the Earth over the Moon; `null` takes it away. */
  setBodyInSky(b: BodyInSky | null): void;
  /**
   * Shows the Moon beside the Earth or the Earth beside the Moon, as a ball in a corner that is large enough to be pressed. Only while the
   * whole globe is seen; near the ground it fades away, and never on a flat map. Its picture comes with this package. `null` removes it.
   */
  setNeighbour(n: Neighbour | null): void;
  /** Another world on the screen now that can be pressed. */
  neighbour(): NeighbourSpot | null;
  /**
   * Goes to another world in one movement of the camera: this globe leaves, the other one comes and becomes a new map in the same container.
   * If that map is not ready its ball waits. Until `done` this map takes no gestures and has no events but `error`; whatever moves its camera
   * ends the way at once. With `prefers-reduced-motion`, or from a flat map, one map dissolves into the other. A second call is an error.
   */
  travelTo(o: TravelOptions): Passage;
  /**
   * Flies over the ground of another body, looking ahead: first to the beginning, then along the points. With `prefers-reduced-motion`
   * the camera is at the end at once. 2..10000 points; a wrong value, or a map of the Earth, is a `TypeError`.
   */
  flight(path: readonly Waypoint[]): Playback;
  /**
   * 0..1 for classes of the map (`CLASS_NAMES`: `river`, `forest`, `cafe`, …), multiplied by the opacity of their group. At 0 a class is
   * not drawn, has no labels and is not found by `queryFeatures`. Classes not named keep theirs. Throws a `TypeError` for an unknown
   * name and then changes nothing.
   */
  setClassOpacity(classes: readonly string[], opacity: number): void;
  /**
   * 0..1, multiplied by `opacity` of the overlay, also of an image overlay with this id. Cheap: nothing is computed again. Kept until
   * the overlay is removed.
   */
  setOverlayOpacity(id: string, opacity: number): void;
  /** Parts of overlays near a place of the container, topmost first: groups, points, flows, then lines and areas, then cells. Heat has no parts. */
  queryOverlays(point: [number, number], radius?: number): OverlayHit[];
  addMarker(o: MarkerOptions): Marker;
  /** Returns a function that removes the listener. */
  on<E extends keyof MapEvents>(e: E, f: (v: MapEvents[E]) => void): () => void;
  stats(): MapStats;
  /**
   * What the map shows now as a picture, without markers and other elements over it, in pixels of the screen. Rejects when the map is gone.
   * Wait for `idle` first if everything must be there.
   */
  snapshot(type?: 'image/png' | 'image/jpeg', quality?: number): Promise<Blob>;
  /**
   * Films the map: from now on time goes only by `frame`, also for `play`, `flyTo` and effects; gestures do nothing. The picture has
   * `width` × `height` CSS pixels, `ratio` pixels in each (default 1), whatever the size of the container is. A second recording is an error.
   */
  record(o: { width: number; height: number; ratio?: number }): Recording;
  resize(): void;
  destroy(): void;
}
