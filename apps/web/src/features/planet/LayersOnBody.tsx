import type { LngLat } from '@jafari/maps';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { useHoverName } from '../layers/LayersOnMap';
import { type FrameName, getValues, say, tileUrl } from './api';
import { type Shown, useBody, useShown } from './body';
import { able, useBodyMap } from './sdk';
import { useReading } from './words';

/** The base and what lies over it. */
export function LayersOnBody() {
  const shown = useShown();
  return (
    <>
      {shown.map((s, i) => (
        <Picture key={s.layer.id} shown={s} order={i} />
      ))}
      <ValueUnderMouse shown={shown} />
    </>
  );
}

function Picture({ shown: { layer, opacity }, order }: { shown: Shown; order: number }) {
  const map = useBodyMap();
  const { id: body, dataset } = useBody();
  const id = `body/${layer.id}`;
  useEffect(() => {
    able(map, 'setPlanetLayer')?.(id, { url: (frame: FrameName, z, x, y) => tileUrl(body, dataset.version, layer.id, frame, z, x, y), frames: layer.frames, opacity, order });
  }, [map, id, body, dataset.version, layer, opacity, order]);
  useEffect(() => () => able(map, 'setPlanetLayer')?.(id, null), [map, id]);
  return null;
}

const KEEP = 300;
/** After a failure the server is left alone for a while, ms. */
const PAUSE = 10_000;

/** The number behind the colour under a resting mouse; a finger opens "What is here". */
function ValueUnderMouse({ shown }: { shown: readonly Shown[] }) {
  const map = useBodyMap();
  const lang = useLang();
  const reading = useReading();
  const { id: body } = useBody();
  // The topmost first.
  const on = useMemo(() => shown.filter((s) => s.layer.values && s.opacity > 0).map((s) => s.layer).reverse().slice(0, 16), [shown]);
  const ids = on.map((l) => l.id).join();
  const known = useRef(new Map<string, Record<string, (number | null)[]>>());
  const asked = useRef<{ key: string; ctl: AbortController } | null>(null);
  const quiet = useRef(0);
  const [came, tell] = useState(0);
  useEffect(() => () => asked.current?.ctl.abort(), []);
  const ask = (at: LngLat, key: string) => {
    if (asked.current?.key === key || Date.now() < quiet.current) return;
    asked.current?.ctl.abort();
    const mine = (asked.current = { key, ctl: new AbortController() });
    getValues(body, [at], ids.split(','), mine.ctl.signal)
      .then((values) => {
        if (known.current.size >= KEEP) known.current.delete(known.current.keys().next().value!);
        known.current.set(key, values);
        tell((n) => n + 1);
      })
      .catch(() => {
        if (!mine.ctl.signal.aborted) quiet.current = Date.now() + PAUSE;
      })
      .finally(() => {
        if (asked.current === mine) asked.current = null;
      });
  };
  useHoverName(
    map,
    (p) => {
      if (!map) return null;
      const at = map.unproject(p);
      const back = at.every(Number.isFinite) ? map.project(at) : null;
      // Beside the globe there is no place.
      if (!back || !(Math.hypot(back[0] - p[0], back[1] - p[1]) < 4)) return null;
      const near: LngLat = [+at[0].toFixed(3), +at[1].toFixed(3)];
      const key = `${ids} ${near}`;
      const values = known.current.get(key);
      if (!values) return ask(near, key), null;
      return (
        on
          .flatMap((l) => {
            const v = values[l.id]?.[0];
            return v === null || v === undefined ? [] : [on.length > 1 ? `${say(l.names, lang, l.id)}: ${reading(l, v)}` : reading(l, v)];
          })
          .join(', ') || null
      );
    },
    () => on.length > 0,
    `${came} ${ids}`,
    -1,
  );
  return null;
}
