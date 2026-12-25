import { useEffect, useRef } from 'react';
import { type CatalogLayer, imageUrl, timeFor } from '../../lib/catalog';
import { useStore } from '../../lib/store';
import { useMap } from '../../map/controller';
import { useNow } from '../layers/Fresh';
import { useSpot } from '../layers/PictureOnMap';
import { mix, time } from './store';
import { assign, mixed, NO_SLOTS } from './time';

/** Loaded and not seen: a picture that is wholly transparent is not asked for. */
const UNSEEN = 0.004;
/** Above the pictures of days. */
const ORDER = 10;

/**
 * The picture of a model for the chosen time. While the times are played there are two: the next one is loaded unseen and then takes
 * the place of this one. Sums over an interval are not blended, half of one and half of another is neither.
 * The moving particles of the wind belong here too, as soon as the engine draws them.
 */
export function ForecastPicture({ layer: l, opacity }: { layer: CatalogLayer; opacity: number }) {
  const map = useMap();
  const now = useNow();
  const r = l.raster!;
  const at = timeFor(r.times, useStore(time, (s) => s.at), now)?.at ?? null;
  const next = useStore(time, (s) => s.ahead);
  const ahead = r.times.some((x) => x.at === next) && next !== at ? next : null;
  const sums = r.times.some((x) => x.since !== null);
  const { bounds, maxZoom } = useSpot(r);
  const slots = useRef(NO_SLOTS);
  const id = (i: number) => `cat/${l.id}${i ? '/2' : ''}`;

  /** Opacities of the two now. */
  const shares = () => {
    if (ahead === null) return { under: opacity, over: 0 };
    const t = mix.get().t;
    const { under, over } = mixed(opacity, sums ? Number(t >= 0.5) : t);
    return { under: Math.max(UNSEEN, under), over: Math.max(UNSEEN, over) };
  };

  useEffect(() => {
    if (!map || at === null) return;
    const s = (slots.current = assign(slots.current, at, ahead));
    const { under, over } = shares();
    s.times.forEach((x, i) => {
      const seen = i === s.main;
      if (x === null) return map.setImageOverlay(id(i), null);
      map.setImageOverlay(id(i), { url: imageUrl(l, x), minZoom: r.minZoom, maxZoom, bounds, opacity: 1, order: seen ? ORDER : ORDER + 1 });
      // The two opacities are multiplied: all of it is in the one that can change without the picture.
      map.setOverlayOpacity(id(i), seen ? under : over);
    });
    // Another version has other addresses.
  }, [map, l.id, r.version, at, ahead, bounds, maxZoom, opacity]);

  useEffect(() => {
    if (!map || ahead === null) return;
    return mix.subscribe(() => {
      const { under, over } = shares();
      const { main } = slots.current;
      map.setOverlayOpacity(id(main), under);
      map.setOverlayOpacity(id(1 - main), over);
    });
  }, [map, l.id, ahead, opacity, sums]);

  useEffect(
    () => () => {
      slots.current = NO_SLOTS;
      map?.setImageOverlay(id(0), null);
      map?.setImageOverlay(id(1), null);
    },
    [map, l.id],
  );
  return null;
}
