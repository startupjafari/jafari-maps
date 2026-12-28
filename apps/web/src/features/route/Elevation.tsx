import type { LngLat } from '@jafari/maps';
import { type KeyboardEvent, type PointerEvent, type ReactNode, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useT } from '../../i18n';
import type { ElevationProfile } from '../../lib/api';
import { useFormat } from '../../lib/format';
import { type PinSpec, usePins } from '../../map/controller';
import { heightRange, nearest, runs, ticks, walker } from './profile';
import { usePointed } from './usePointed';

const PLOT = 116;
const TOP = 6;
const AXIS = 22;
const RIGHT = 6;

interface Props {
  profile: ElevationProfile;
  geometry: LngLat[];
  /** What else is known about the line, shown beside the climb. */
  more?: readonly (readonly [label: string, value: string])[];
  notes?: ReactNode;
  /** Heights are counted from the sea; other bodies have none. */
  sea?: boolean;
}

/** Heights along a route or a measured line. The pointer, a finger or the arrow keys pick a sample, shown in
 *  words above the plot and as a point on the map, which itself stays where it is. A mouse over the line on
 *  the map picks the sample as well. */
export function Elevation({ profile, geometry, more = [], notes, sea = true }: Props) {
  const t = useT();
  const f = useFormat();
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [picked, setPicked] = useState<number | null>(null);
  const { distance, height } = profile;
  const last = distance.length - 1;
  const total = distance[last] ?? 0;
  useEffect(() => setPicked(null), [profile]);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth);
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => ro.disconnect();
  }, []);

  const metres = (v: number) => `${f.number(v)}\u00A0${t.units.m}`;
  const describe = (i: number) => {
    const h = height[i] ?? null;
    return t.route.at(h === null ? t.route.unknownHeight : metres(h), distance[i] ? f.distance(distance[i]) : `0\u00A0${t.units.m}`);
  };
  const now = picked !== null && picked <= last ? picked : null;

  const place = useMemo(() => walker(geometry), [geometry]);
  usePins(
    useMemo((): PinSpec[] => (now === null || !total ? [] : [{ key: 'track', kind: 'track', position: place(distance[now]! / total), label: describe(now) }]), [now, place, distance, total, t]),
  );

  const pointed = useCallback((share: number | null) => setPicked(share === null ? null : nearest(distance, share * total)), [distance, total]);
  usePointed(geometry, pointed);

  const [lo, hi] = heightRange(profile);
  const marks = ticks(lo, hi, 4);
  const left = 10 + 7 * Math.max(...marks.map((v) => f.number(v).length));
  const x = (d: number) => left + (total ? d / total : 0) * (width - left - RIGHT);
  const y = (h: number) => TOP + (1 - (h - lo) / (hi - lo)) * PLOT;
  const shape = useMemo(() => runs(profile), [profile]);
  const path = (run: [number, number][]) => run.map(([d, h], i) => `${i ? 'L' : 'M'}${x(d).toFixed(1)} ${y(h).toFixed(1)}`).join('');
  const floor = TOP + PLOT;

  const pick = (e: PointerEvent) => {
    const r = box.current!.getBoundingClientRect();
    setPicked(nearest(distance, ((e.clientX - r.left - left) / (width - left - RIGHT)) * total));
  };
  const keys = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape' && now !== null) {
      // The first press puts the point away, the next one closes the sheet.
      e.preventDefault();
      return setPicked(null);
    }
    const from = now ?? 0;
    const to = { ArrowRight: from + 1, ArrowUp: from + 1, ArrowLeft: from - 1, ArrowDown: from - 1, PageUp: from + 10, PageDown: from - 10, Home: 0, End: last }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    setPicked(Math.max(0, Math.min(last, to)));
  };
  const facts = [
    [t.route.ascent, metres(profile.ascent)],
    [t.route.descent, metres(profile.descent)],
    ...more,
    [t.route.lowest, metres(profile.min)],
    [t.route.highest, metres(profile.max)],
  ] as const;
  return (
    <div className="section">
      <h3>{t.route.elevation}</h3>
      <dl className="climb">
        {facts.map(([label, v]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{v}</dd>
          </div>
        ))}
      </dl>
      <p id={`${id}-text`} className="jm-sr">
        {t.route.summary({ length: f.distance(total), ascent: metres(profile.ascent), descent: metres(profile.descent), min: metres(profile.min), max: metres(profile.max) }, sea)}
        {more.map(([label, v]) => ` ${label}: ${v}.`)}
      </p>
      <div>
        <p className={now === null ? 'profile__now muted' : 'profile__now jm-num'} aria-hidden>
          {now === null ? t.route.profileHint : describe(now)}
        </p>
        <div
          ref={box}
          className="profile"
          role="slider"
          tabIndex={0}
          aria-label={t.route.elevation}
          aria-describedby={`${id}-text`}
          aria-valuemin={0}
          aria-valuemax={Math.round(total)}
          aria-valuenow={Math.round(distance[now ?? 0] ?? 0)}
          aria-valuetext={describe(now ?? 0)}
          onPointerDown={pick}
          onPointerMove={pick}
          // A lifted finger leaves the point in place, to look at it; a mouse takes it away.
          onPointerLeave={(e) => e.pointerType === 'mouse' && setPicked(null)}
          onFocus={(e) => e.currentTarget.matches(':focus-visible') && setPicked((v) => v ?? 0)}
          onBlur={() => setPicked(null)}
          onKeyDown={keys}
        >
          {width > 0 && (
            <svg width={width} height={floor + AXIS} aria-hidden>
              {marks.map((v) => (
                <g key={v}>
                  <line className="profile__grid" x1={left} x2={width - RIGHT} y1={y(v)} y2={y(v)} />
                  <text x={left - 8} y={y(v)} dy="0.35em" textAnchor="end">
                    {f.number(v)}
                  </text>
                </g>
              ))}
              {ticks(0, total, width < 300 ? 3 : 4).map((v) => (
                <text key={v} x={x(v)} y={floor + AXIS - 5} textAnchor={v === 0 ? 'start' : width - x(v) < 24 ? 'end' : 'middle'}>
                  {v === 0 ? '0' : f.distance(v)}
                </text>
              ))}
              <line className="profile__axis" x1={left} x2={width - RIGHT} y1={floor} y2={floor} />
              {shape.map((run) =>
                run.length > 1 ? (
                  <g key={run[0]![0]}>
                    <path className="profile__area" d={`${path(run)}V${floor}H${x(run[0]![0]).toFixed(1)}Z`} />
                    <path className="profile__line" d={path(run)} />
                  </g>
                ) : (
                  <circle key={run[0]![0]} className="profile__dot" cx={x(run[0]![0])} cy={y(run[0]![1])} r={2} />
                ),
              )}
              {now !== null && (
                <>
                  <line className="profile__cross" x1={x(distance[now]!)} x2={x(distance[now]!)} y1={TOP} y2={floor} />
                  {height[now] != null && <circle className="profile__dot profile__dot--now" cx={x(distance[now]!)} cy={y(height[now])} r={5} />}
                </>
              )}
            </svg>
          )}
        </div>
      </div>
      {height.includes(null) && <p className="muted small">{t.route.gaps}</p>}
      {notes}
    </div>
  );
}
