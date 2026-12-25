import { useEffect, useRef } from 'react';
import { useStore } from '../../lib/store';
import { useMap } from '../../map/controller';
import { useWindow } from '../analytics/store';
import { useCatalog } from '../layers/store';
import { within } from './box';
import { BLEND, time, useForecasts, useForecastTime } from './store';
import { getWind, known, useWindOn, windLayer, windState, windUrl } from './wind';

/** Between two windows of one time the numbers are the same: only the edge changes. */
const MOVED = 250;
const CHANGED = 800;
const AGAIN = 30_000;

/** The wind of the time the pictures are of. Particles or, where nothing should move, arrows: the engine chooses. */
export function WindOnMap() {
  const map = useMap();
  const on = useWindOn();
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const [picture] = useForecasts();
  const layer = windLayer(layers, picture);
  const seen = useForecastTime(picture)?.at ?? null;
  const ahead = useStore(time, (s) => s.ahead);
  const playing = useStore(time, (s) => s.playing);
  const view = useWindow(on && picture ? map : null);
  const drawn = useRef<string | null>(null);
  // Not every quantity has every time; the wind of another hour under this one would be a lie.
  const at = layer?.raster?.times.some((t) => t.at === seen) ? seen : null;
  const box = view && layer ? within(view.bbox, layer.raster!.bbox) : null;
  const url = map && on && layer && at !== null && box ? windUrl(layer, at, box) : null;
  const next = url && ahead !== null && ahead !== at && layer!.raster!.times.some((t) => t.at === ahead) ? windUrl(layer!, ahead, box!) : null;

  const off = () => {
    if (drawn.current !== null) map?.setWind(null);
    drawn.current = null;
  };
  useEffect(() => {
    if (!on || !picture) return void (off(), windState.set({ is: 'off' }));
    if (!url) return void (off(), windState.set({ is: !layer || at === null ? 'none' : view ? 'outside' : 'loading' }));
    const ctl = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const run = () => {
      if (known(url) === undefined) windState.set({ is: 'loading' });
      getWind(url, ctl.signal)
        .then((field) => {
          if (ctl.signal.aborted) return;
          if (!field) return void (off(), windState.set({ is: 'outside' }));
          const what = `${layer!.id} ${at}`;
          map!.setWind(field, { ms: drawn.current === null ? 0 : drawn.current === what ? MOVED : playing ? BLEND : CHANGED });
          drawn.current = what;
          windState.set({ is: 'shown' });
        })
        .catch(() => {
          if (ctl.signal.aborted) return;
          // What moves would be the wind of another time or place.
          off();
          windState.set({ is: 'failed' });
          timer = setTimeout(run, AGAIN);
        });
    };
    run();
    return () => {
      ctl.abort();
      clearTimeout(timer);
    };
  }, [map, on, url, !picture, !layer, at === null, !view]);
  // The next one is here before it is shown.
  useEffect(() => {
    if (!next) return;
    const ctl = new AbortController();
    getWind(next, ctl.signal).catch(() => {});
    return () => ctl.abort();
  }, [next]);
  useEffect(() => () => void (off(), windState.set({ is: 'off' })), [map]);
  return null;
}
