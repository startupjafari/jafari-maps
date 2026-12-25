import type { Playback } from '@jafari/maps';
import { toast } from '@jafari/maps-ui';
import { tourDict } from '../../i18n/tour';
import { nearestSettlement } from '../../lib/api';
import { datasets } from '../../lib/data';
import { newId } from '../../lib/id';
import { settings } from '../../lib/settings';
import { isObject, load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { mapState } from '../../map/controller';
import { holdCamera } from '../route/follow';
import { MOST, readScenes, type Scene, shotOf } from './scenes';

interface Tour {
  scenes: readonly Scene[];
  loop: boolean;
  /** Without the browser around it. */
  wide: boolean;
  /** The browser has kept the last change. */
  kept: boolean;
}
export function restore(): Tour {
  const v = load('tour', isObject, {});
  return { scenes: readScenes(v.scenes), loop: v.loop === true, wide: v.wide === true, kept: true };
}
export const tour = createStore<Tour>(restore());
export const useTour = <R>(select: (s: Tour) => R) => useStore(tour, select);
export function change(patch: Partial<Omit<Tour, 'kept'>>) {
  tour.set(patch);
  const { scenes, loop, wide } = tour.get();
  tour.set({ kept: save('tour', { scenes, loop, wide }) });
}
export const patchScene = (id: string, patch: Partial<Scene>) => change({ scenes: tour.get().scenes.map((s) => (s.id === id ? { ...s, ...patch } : s)) });

const words = () => tourDict[settings.get().language];

/** What is seen now. */
const view = () => {
  const { map } = mapState.get();
  if (!map) return null;
  const { center, zoom, bearing, pitch } = map.camera();
  return { center, zoom, bearing, pitch, sun: null };
};
export function addScene(): Scene | null {
  const now = view();
  const { scenes } = tour.get();
  if (!now || scenes.length >= MOST) return null;
  const { language } = settings.get();
  const name = words().scene(String(scenes.length + 1));
  const s: Scene = { ...now, id: newId(), name, way: null, hold: 3, orbit: 0 };
  change({ scenes: [...scenes, s] });
  const { current } = datasets.get();
  // A city by its name: only when it is a city that is looked at, and nobody has given a name meanwhile.
  if (current && s.zoom >= 9)
    nearestSettlement(s.center, language, current.id).then(
      (h) => h && (h.distance ?? Infinity) < 15_000 && tour.get().scenes.find((x) => x.id === s.id)?.name === name && patchScene(s.id, { name: h.name }),
      () => {},
    );
  return s;
}
export function retake(id: string) {
  const now = view();
  if (now) patchScene(id, now);
}
export function moveScene(id: string, by: -1 | 1): number | null {
  const scenes = [...tour.get().scenes];
  const from = scenes.findIndex((s) => s.id === id);
  const to = from + by;
  if (from < 0 || to < 0 || to >= scenes.length) return null;
  scenes.splice(to, 0, ...scenes.splice(from, 1));
  change({ scenes });
  return to;
}

// ------------------------------------------------------------------- playing --

interface Playing {
  scenes: readonly Scene[];
  index: number;
  paused: boolean;
}
export const playing = createStore<{ now: Playing | null }>({ now: null });
export const usePlaying = () => useStore(playing, (s) => s.now);
let show: Playback | null = null;
/** Ended by its button, not by a hand on the map. */
let asked = false;

export function play(scenes: readonly Scene[], o: { loop: boolean; wide: boolean }) {
  const { map } = mapState.get();
  if (!map || !scenes.length) return;
  show?.stop();
  // A trip leads the camera as well.
  holdCamera(false);
  asked = false;
  playing.set({ now: { scenes, index: 0, paused: false } });
  const mine = (show = map.play(scenes.map(shotOf), {
    loop: o.loop,
    onShot(index) {
      const { now } = playing.get();
      if (now?.scenes === scenes) playing.set({ now: { ...now, index } });
    },
  }));
  document.documentElement.dataset.show = '';
  // A browser may refuse: the show goes on in its window.
  if (o.wide) document.documentElement.requestFullscreen?.().catch(() => {});
  void mine.done.then((how) => {
    if (show !== mine) return;
    show = null;
    playing.set({ now: null });
    delete document.documentElement.dataset.show;
    if (document.fullscreenElement === document.documentElement) void document.exitFullscreen().catch(() => {});
    if (how === 'stopped' && !asked) toast(words().hand);
  });
}
export function stopShow() {
  asked = true;
  show?.stop();
}
export function pauseShow(paused: boolean) {
  const { now } = playing.get();
  if (!now || !show) return;
  show.pause(paused);
  playing.set({ now: { ...now, paused } });
}
