import type { CatalogLayer } from '../../lib/catalog';
import { nav, refine } from '../../lib/nav';
import { type Settings, settings, STYLE_FACTS, useSettings, useStyle } from '../../lib/settings';
import { createStore, useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';
import { useCatalog } from '../layers/store';
import { groundPictures } from '../view/ground';

/** `at`: a moment of its own, from the address; it goes before what is kept in the browser. */
export type SunChoice = 'off' | 'now' | 'at';
export function useSun(): { choice: SunChoice; time: number | null } {
  const time = useStore(nav, (n) => n.time);
  const own = useSettings((s) => s.atmosphere.sun);
  return { choice: time === null ? own : 'at', time };
}

export const setSky = (patch: Partial<Settings['atmosphere']>) => settings.set({ atmosphere: { ...settings.get().atmosphere, ...patch } });

const MINUTE = 60_000;
export function chooseSun(c: SunChoice) {
  clearTimeout(writing);
  // It starts from this moment: the address keeps whole minutes.
  if (c === 'at') return refine({ time: nav.get().time ?? Math.floor(Date.now() / MINUTE) * MINUTE });
  setSky({ sun: c });
  refine({ time: null });
}

let writing: ReturnType<typeof setTimeout> | undefined;
/** The Sun follows the slider; the address is written when it stops: browsers limit how often it may change. */
export function moveSun(time: number) {
  nav.set({ time });
  clearTimeout(writing);
  writing = setTimeout(() => refine({}), 300);
}

/** The day of a moment by the clock of the device, as a date field has it, and minutes since its midnight. */
export function local(time: number): { day: string; minutes: number } {
  const d = new Date(time);
  const two = (n: number) => String(n).padStart(2, '0');
  return { day: `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`, minutes: d.getHours() * 60 + d.getMinutes() };
}
/** `null`: no such day, or one the Sun is not counted for. */
export function moment(day: string, minutes: number): number | null {
  const m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(day);
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]) - 1, Number(m[3])];
  const at = new Date(y, mo, d, 0, minutes).getTime();
  return at >= Date.UTC(1900, 0) && at < Date.UTC(2100, 0) && local(at).day === day ? at : null;
}

/** Turns by itself now. Not kept: a page that opens moves nothing. */
export const spinning = createStore<{ on: boolean }>({ on: false });
/** Degrees a second: a turn in two minutes. Closer than `SPIN_ZOOM` it would be a race. */
export const SPIN = 3;
export const SPIN_ZOOM = 5;

/** Buildings rise from here on, and with them their shadows. */
export const SHADOW_ZOOM = 14.2;

const bySource = (list: readonly CatalogLayer[] | undefined, id: string) => list?.find((l) => (l.source?.id ?? l.id) === id && l.raster && !l.closed) ?? null;
/** The pictures the globe wears, if the server has them. */
export const dayPicture = (list?: readonly CatalogLayer[]) => bySource(list, 'gibs-blue-marble');
export const nightPicture = (list?: readonly CatalogLayer[]) => bySource(list, 'gibs-black-marble');

/** The pictures belong to the globe: they leave between these zooms, before it has become a plane, where the map itself says more. */
export const FADE = [6.2, 4.6] as const;

/**
 * What of them the map has now. Close to the ground they are not seen (`far` is false), but their coarse tiles are there for a fast zoom out.
 * The satellite style has a ground of its own.
 */
export function useGlobePictures(): { far: boolean; day: CatalogLayer | null; night: CatalogLayer | null; wanted: boolean } {
  const list = useCatalog((s) => s.catalog?.layers);
  const globe = useSettings((s) => s.projection === 'globe');
  const far = useStore(cameraStore, (c) => c.zoom < FADE[0]);
  const picture = useSettings((s) => s.atmosphere.picture);
  const own = STYLE_FACTS[useStyle()].picture && groundPictures(list ?? []).length > 0;
  const sun = useSun().choice !== 'off';
  return { far, day: globe && picture && !own ? dayPicture(list) : null, night: globe && sun ? nightPicture(list) : null, wanted: globe && (picture || sun) };
}
