import type { LngLat } from '@jafari/maps';
import { Note, Range, Skeleton } from '@jafari/maps-ui';
import { type KeyboardEvent, type PointerEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { getElevations } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { useTheme } from '../../lib/settings';
import { PER_REQUEST } from '../measure/heights';
import { walker } from '../route/profile';
import { Failure } from '../search/SearchSheet';
import { useBody, useWords } from './body';
import { azimuth, curved, distance, towards } from './geo';
import { type Strip, strip3d } from './strip';

const [ALONG, ACROSS] = [72, 21];
const HEIGHT = 220;

/** A strip of the ground on both sides of the line, cut out and turned by hand: what a flat profile cannot show. */
export function Relief3d({ line }: { line: LngLat[] }) {
  const c = useWords();
  const f = useFormat();
  const lang = useLang();
  const theme = useTheme();
  const { dataset, radius } = useBody();
  const way = useMemo(() => {
    const points = curved(line);
    const long = line.reduce((s, p, i) => (i ? s + distance(line[i - 1]!, p, radius) : 0), 0);
    const wide = long * 0.32;
    const at = walker(points);
    const grid = Array.from({ length: ALONG }, (_, i) => {
      const share = i / (ALONG - 1);
      const [a, b] = [at(Math.max(0, share - 0.005)), at(Math.min(1, share + 0.005))];
      const course = azimuth(a, b);
      const p = at(share);
      return Array.from({ length: ACROSS }, (_, j) => {
        const off = (j / (ACROSS - 1) - 0.5) * wide;
        return off ? towards(p, course + 90, off, radius) : p;
      });
    });
    return { long, wide, points: grid.flat() };
  }, [line, radius]);
  const { data, error, reload, waiting } = useLoad(
    dataset.terrain && way.long > 0 ? `${dataset.version} ${JSON.stringify(line)}` : null,
    async (s) => {
      const parts: LngLat[][] = [];
      for (let i = 0; i < way.points.length; i += PER_REQUEST) parts.push(way.points.slice(i, i + PER_REQUEST));
      return (await Promise.all(parts.map((p) => getElevations(p, dataset.id, s)))).flat();
    },
    { delay: 400 },
  );
  const strip = useMemo((): Strip | null => (data && data.length === way.points.length && data.some((h) => h !== null) ? { along: ALONG, across: ACROSS, long: way.long, wide: way.wide, heights: data } : null), [data, way]);
  const [turn, setTurn] = useState(-28);
  const [higher, setHigher] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, [!strip]);
  // As high as makes a hill of the highest place: the true ratio of a long line is a flat plate.
  const range = useMemo(() => {
    const known = strip ? strip.heights.filter((h) => h !== null) : [0];
    return Math.max(1, known.reduce((a, b) => Math.max(a, b), -Infinity) - known.reduce((a, b) => Math.min(a, b), Infinity));
  }, [strip]);
  const usual = Math.max(1, Math.min(30, Math.round((way.long * 0.16) / range)));
  const times = higher ?? usual;
  useEffect(() => {
    const el = canvas.current;
    if (!el || !strip || !width) return;
    const ratio = Math.min(devicePixelRatio || 1, 2);
    el.width = width * ratio;
    el.height = HEIGHT * ratio;
    const g = el.getContext('2d');
    if (!g) return;
    const color = getComputedStyle(document.documentElement).getPropertyValue('--jm-measure').trim();
    const frame = requestAnimationFrame(() => {
      g.setTransform(ratio, 0, 0, ratio, 0, 0);
      strip3d(g, strip, { width, height: HEIGHT, turn, times, color, dark: theme === 'dark' });
    });
    return () => cancelAnimationFrame(frame);
  }, [strip, width, turn, times, theme]);

  const from = useRef<{ x: number; turn: number } | null>(null);
  const wrap = (v: number) => ((((v + 180) % 360) + 360) % 360) - 180;
  const drag = (e: PointerEvent) => from.current && setTurn(wrap(from.current.turn + (e.clientX - from.current.x) * 0.6));
  const keys = (e: KeyboardEvent) => {
    const by = { ArrowLeft: -10, ArrowRight: 10 }[e.key];
    if (!by || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    setTurn((v) => wrap(v + by));
  };
  if (!dataset.terrain || way.long <= 0) return null;
  return (
    <div className="section">
      <h3>{c.relief3d.title}</h3>
      {error ? (
        <Failure error={error} retry={reload} waiting={waiting} />
      ) : !data ? (
        <Skeleton height={HEIGHT} />
      ) : !strip ? (
        <Note>{c.measure.noHeights}</Note>
      ) : (
        <>
          <div
            ref={box}
            className="strip"
            role="slider"
            tabIndex={0}
            aria-label={c.relief3d.turn}
            aria-valuemin={-180}
            aria-valuemax={180}
            aria-valuenow={Math.round(turn)}
            aria-valuetext={`${Math.round(turn)}°`}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              from.current = { x: e.clientX, turn };
            }}
            onPointerMove={drag}
            onPointerUp={() => (from.current = null)}
            onPointerCancel={() => (from.current = null)}
            onKeyDown={keys}
          >
            <canvas ref={canvas} style={{ height: HEIGHT }} aria-hidden />
          </div>
          <Range label={c.relief3d.higher} value={times} min={1} max={30} step={1} text={`×${num(lang, times)}`} onChange={setHigher} />
          <p className="muted small">
            {c.relief3d.about(f.length(way.long), f.length(way.wide))}
            {times > 1 && ` ${c.relief3d.raised(num(lang, times))}`}
          </p>
        </>
      )}
    </div>
  );
}
