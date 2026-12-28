import { useLayoutEffect, useRef } from 'react';
import { useLang } from '../../i18n';
import { weatherDict } from '../../i18n/weather';
import type { CatalogLayer } from '../../lib/catalog';
import { useForecasts } from './store';
import { Timeline } from './Timeline';

/** An interval says more than a moment: the layer with sums speaks for all. */
export const speaker = (on: readonly CatalogLayer[]) => on.find((x) => x.raster?.times[0]?.since != null) ?? on[0];

/** The time of the forecast in the middle below the map, whatever sheet is open: the hand is on it, the eyes are on the map. */
export function TimeDock() {
  const c = weatherDict[useLang()];
  const l = speaker(useForecasts());
  const ref = useRef<HTMLElement>(null);
  const on = !!l;
  // On a phone the buttons and the scale of the map stand on it.
  useLayoutEffect(() => {
    const root = document.documentElement.style;
    if (!on) return;
    const ro = new ResizeObserver(() => root.setProperty('--time-h', `${(ref.current?.offsetHeight ?? 0) + 12}px`));
    ro.observe(ref.current!);
    return () => {
      ro.disconnect();
      root.removeProperty('--time-h');
    };
  }, [on]);
  return l ? (
    <section ref={ref} className="time-dock" aria-label={c.time}>
      <Timeline layer={l} />
    </section>
  ) : null;
}
