import type { DatasetInfo, JafariMap } from '@jafari/maps';
import { nav } from '../../lib/nav';
import type { World } from '../../map/controller';
import { type BodyInfo, type Ephemeris, type FrameName, getBody, getEphemeris, tileUrl } from './api';
import { isData, type Shown, shownLayers, skyOf, whole } from './body';
import { phaseOf } from './geo';
import { momentNow } from './moment';
import { able, type BodyMap } from './sdk';

/** Answers of this visit: the parts of a body come after its map, and must not ask for the same again. */
function once<T>(load: (body: string) => Promise<T>) {
  const got = new Map<string, Promise<T>>();
  return (body: string, version: string): Promise<T> => {
    const key = `${body} ${version}`;
    const had = got.get(key);
    if (had) return had;
    const asked = load(body);
    got.set(key, asked);
    // A failure is asked for again.
    asked.catch(() => got.delete(key));
    return asked;
  };
}
export const bodyInfo = once((b): Promise<BodyInfo> => getBody(b));
export const bodySky = once((b): Promise<Ephemeris> => getEphemeris(b));

const put = new WeakMap<JafariMap, Map<string, string>>();
/** A picture of the ground. The same one again asks for no tiles. */
export function putPicture(map: BodyMap, body: string, version: string, { layer, opacity }: Shown, order: number) {
  const id = `body/${layer.id}`;
  const key = JSON.stringify([body, version, opacity, order]);
  const now = put.get(map) ?? new Map<string, string>();
  put.set(map, now);
  if (now.get(id) === key) return;
  now.set(id, key);
  able(map, 'setPlanetLayer')?.(id, { url: (frame: FrameName, z, x, y) => tileUrl(body, version, layer.id, frame, z, x, y), frames: layer.frames, opacity, order });
}
export function takePicture(map: BodyMap, layer: string) {
  put.get(map)?.delete(`body/${layer}`);
  able(map, 'setPlanetLayer')?.(`body/${layer}`, null);
}

const EARTH_KM = 6371;
/** The light of the moment; `null`: even light. */
export function light(map: BodyMap | null, sky: ReturnType<typeof skyOf> | null) {
  const subsolar = sky?.sun;
  able(map, 'setSunVector')?.(subsolar ? { subsolar, ...(sky.earth ? { earth: sky.earth.position } : {}), time: new Date(sky.at) } : null);
  able(map, 'setReliefShadows')?.(!!subsolar);
}
/** The Earth where it really stands on the sky of the ground: how large, how full and over which place. */
export function hang(map: BodyMap | null, { sun, earth }: ReturnType<typeof skyOf>) {
  able(map, 'setBodyInSky')?.(
    earth?.km ? { id: 'earth', subpoint: earth.position, angularSize: (2 * Math.asin(EARTH_KM / earth.km) * 180) / Math.PI, phase: sun ? 1 - phaseOf(sun, earth.position).lit : 1, distance: earth.km * 1000 } : null,
  );
}

/** All that the first picture of a body needs. */
export async function bodyWorld(id: string, dataset: DatasetInfo): Promise<World> {
  const info = await bodyInfo(id, dataset.version);
  const { radius } = info.body;
  // Without its tables the body has even light, which is no reason to stay away.
  const tables = info.ephemeris ? await bodySky(id, dataset.version).catch(() => undefined) : undefined;
  return {
    id,
    // The engine must know how large the body is: every metre on the map comes from it.
    dataset: { ...dataset, body: { id, radius } } as DatasetInfo,
    first: (side) => whole([0, 0], side),
    // Light words with a dark edge: they are read on every picture and every colour of a layer.
    style: () => 'satellite',
    set(map) {
      const { flat, bodyLayers, time } = nav.get();
      map.setProjection(flat ? 'mercator' : 'globe');
      if (dataset.terrain) map.setRelief({ shading: true, surface: true, contours: false, slopes: false });
      const shown = shownLayers(info.layers, bodyLayers);
      shown.forEach((s, i) => putPicture(map, id, dataset.version, s, i));
      const sky = skyOf(tables, momentNow());
      light(map, time === 'off' || shown.some((s) => isData(s.layer) && s.opacity > 0) ? null : sky);
      hang(map, sky);
      if (able(map, 'setSunVector')) map.setAtmosphere({ stars: true });
    },
  };
}
