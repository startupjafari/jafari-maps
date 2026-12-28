import type { LngLat, Overlay } from '@jafari/maps';
import { Button, IconButton, Note, Segmented, Skeleton, State } from '@jafari/maps-ui';
import {
  ArrowUp, ArrowUpDown, Bike, Car, Clock, CornerUpLeft, CornerUpRight, Download, Flag, Footprints, type LucideIcon, Merge, MoveUpLeft, MoveUpRight, Navigation,
  Plus, RefreshCw, RotateCcw, RouteOff, Trash2, Truck, Undo2,
} from 'lucide-react';
import { type PointerEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { ApiError, type Avoid, getRoute, type Profile, type Route, type Step } from '../../lib/api';
import { nameIn, useWorld } from '../../lib/world';
import { can, profilesOf, useDataset, useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { formatCoords } from '../../lib/geo';
import { writeGeoFile } from '../../lib/geofiles';
import { MAX_POINTS, refine, useNav } from '../../lib/nav';
import { download } from '../../lib/share';
import { fly, framing, inView, type PinSpec, useMap, useMapClick, useMapColors, useOverlay, usePins } from '../../map/controller';
import { Direction } from '../analytics/Direction';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ToggleTile } from '../ToggleTile';
import { Elevation } from './Elevation';
import { start, useTrip } from './follow';
import { Guide } from './Guide';
import { PointField } from './PointField';
import { VehicleForm } from './VehicleForm';
import { avoidable, letter, reorder, resetRoute, setLabel, setPoints, useLabels } from './store';

const AVOID: readonly Avoid[] = ['motorway', 'unpaved', 'ferry', 'toll'];
const PROFILE_ICONS: Record<Profile, LucideIcon> = { car: Car, truck: Truck, foot: Footprints, bicycle: Bike };
const START = { car: 'drive', truck: 'drive', bicycle: 'ride', foot: 'walk' } as const satisfies Record<Profile, string>;
const NO_ROUTE = new Set(['no_route', 'point_too_far', 'outside_coverage']);

/** The trip the map has already shown: opening the panel again must not move it. */
let fitted = '';

export default function RouteSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const dataset = useDataset();
  const going = useTrip((x) => x !== null);
  if (going) return <Guide onClose={onClose} />;
  if (dataset && !can(dataset, 'routing'))
    return (
      <Sheet id="route-off" title={t.route.title} onClose={onClose}>
        <State icon={RouteOff} title={t.route.unavailable} text={t.route.unavailableText} />
      </Sheet>
    );
  return <Planner onClose={onClose} />;
}

function Planner({ onClose }: { onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const dataset = useDataset();
  const map = useMap();
  const colors = useMapColors();
  const f = useFormat();
  const { via, profile, avoid: chosenAvoid, vehicle, alt } = useNav((n) => n);
  const avoid = avoidable(profile, chosenAvoid);
  const profiles = profilesOf(dataset);
  // A link may name a mode this dataset does not have.
  const known = profiles.includes(profile);
  const truck = profile === 'truck';
  const labelOf = useLabels();
  const [target, setTarget] = useState<number | null>(null);
  const [step, setStep] = useState<Step | null>(null);
  const points = via.filter((p) => p !== null);
  const ready = points.length >= 2 && points.length === via.length;

  const { data, error, loading, reload } = useLoad(
    ready && known && dataset ? JSON.stringify([dataset.id, dataset.version, lang, profile, points, avoid, truck && vehicle]) : null,
    (s) => getRoute({ profile, points, alternatives: points.length === 2 ? 2 : 0, lang, avoid, ...(truck && { vehicle }) }, dataset!.id, s),
    { keep: true, delay: 60 },
  );
  const routes = ready && known && !error ? (data?.routes ?? []) : [];
  const chosen = routes[Math.min(alt, routes.length - 1)] ?? null;
  const nameOf = (i: number) => {
    const p = via[i];
    if (!p) return '';
    const known = labelOf(p);
    if (known) return known;
    // Indices of answer and question agree only when every point is set.
    const w = !loading && data?.waypoints.length === via.length ? data.waypoints[i] : undefined;
    return w?.name && w.distance < 60 ? w.name : formatCoords(p);
  };

  // Show a new trip whole, but leave the map alone while points are dragged in view.
  useEffect(() => {
    if (!map || !chosen) return;
    const key = JSON.stringify(points);
    if (fitted === key) return;
    const first = !fitted;
    fitted = key;
    const [w, s, e, n] = chosen.bbox;
    if (first || !inView([w, s]) || !inView([e, n])) map.fitBounds(chosen.bbox, { padding: framing(56), maxZoom: 17 });
  });
  useEffect(() => setStep(null), [chosen]);

  useMapClick((e) => {
    const i = target !== null && target < via.length ? target : via.indexOf(null);
    if (i < 0) return false;
    const f = e.features.find((x) => x.name && (x.layer === 'poi' || x.layer === 'place'));
    const p = f?.position ?? e.lngLat;
    if (f) setLabel(p, f.name);
    setPoints(via.with(i, p));
    setTarget(null);
    return true;
  });

  usePins(
    via.flatMap((p, i): PinSpec[] =>
      p
        ? [
            {
              key: `via-${i}`,
              position: p,
              kind: 'pin',
              text: letter(i),
              label: `${t.route.point(letter(i))}: ${nameOf(i)}`,
              onDragEnd: (to) => setPoints(via.with(i, to)),
            },
          ]
        : [],
    ),
  );
  const line = useMemo(
    (): Overlay | null =>
      chosen && {
        type: 'line',
        coordinates: chosen.geometry,
        color: colors.route,
        width: 6,
        order: 21,
        outline: { color: colors.casing, width: 2 },
      },
    [chosen, colors],
  );
  const way = useMemo(() => (chosen ? [chosen.geometry] : []), [chosen]);
  const others = useMemo((): Overlay | null => {
    const rest = routes.filter((r) => r !== chosen).map((r) => r.geometry);
    return rest.length ? { type: 'line', coordinates: rest, color: colors.routeAlt, width: 5, order: 20, outline: { color: colors.casing, width: 1.5 } } : null;
  }, [routes.length, chosen, colors]);
  const mark = useMemo((): Overlay | null => {
    if (!step || !chosen) return null;
    const steps = chosen.legs.flatMap((l) => l.steps);
    const next = steps[steps.indexOf(step) + 1];
    const part = chosen.geometry.slice(step.geometry_index, (next?.geometry_index ?? step.geometry_index) + 1);
    return part.length > 1
      ? { type: 'line', coordinates: part, color: colors.text, width: 3, order: 22 }
      : { type: 'points', coordinates: [step.position], color: colors.text, width: 12, order: 22 };
  }, [step, chosen, colors]);
  useOverlay('route-alt', others);
  useOverlay('route', line);
  useOverlay('route-step', mark);

  const update = (i: number, p: LngLat, label?: string) => {
    if (label) setLabel(p, label);
    setPoints(via.with(i, p));
    setTarget(null);
  };
  const { list, dragging, offset, shiftOf, grip, say, moveBy } = useReorder(via, setPoints);

  return (
    <Sheet
      mapFirst={step}
      id="route"
      title={t.route.title}
      heading={
        // The answer is below the form and may be off the screen, so its gist is told here too.
        chosen ? (
          <p className="jm-num" aria-live="polite">
            <b>{f.duration(chosen.duration)}</b>, {f.distance(chosen.distance)}
          </p>
        ) : (
          ready && !loading && error && <p className="muted">{NO_ROUTE.has(error.code) ? t.route.none : error.code === 'timeout' ? t.route.slow : explain(error).title}</p>
        )
      }
      onClose={onClose}
      actions={
        <>
          <IconButton label={t.route.reverse} icon={ArrowUpDown} disabled={points.length < 1} onClick={() => setPoints([...via].reverse())} />
          <IconButton label={t.route.clear} icon={Trash2} disabled={points.length < 1 && via.length === 2} onClick={resetRoute} />
        </>
      }
    >
      <div className="section">
        <h3>{t.route.profile}</h3>
        <Segmented
          label={t.route.profile}
          value={profile}
          onChange={(p) => refine({ profile: p, alt: 0 })}
          options={profiles.map((p) => ({ value: p, label: t.route[p], icon: PROFILE_ICONS[p] }))}
        />
      </div>
      <div className="section">
        <h3>{t.route.points}</h3>
        <ol ref={list} className="vias">
          {via.map((p, i) => (
            <PointField
              key={i}
              index={i}
              count={via.length}
              value={p}
              label={nameOf(i)}
              onPick={(q, l) => update(i, q, l)}
              onRemove={via.length > 2 ? () => setPoints(via.filter((_, k) => k !== i)) : undefined}
              onMove={(to) => moveBy(i, to)}
              grip={(e) => grip(e, i)}
              lifted={dragging === i}
              shift={dragging === i ? offset : shiftOf(i)}
              onFocus={() => setTarget(i)}
            />
          ))}
        </ol>
        <p className="jm-sr" aria-live="polite">
          {say && t.route.moved(letter(say.from), say.to + 1)}
        </p>
        <Button icon={Plus} block disabled={via.length >= MAX_POINTS || points.length < via.length} onClick={() => setPoints([...via, null])}>
          {t.route.add}
        </Button>
      </div>
      {truck && known && <VehicleForm value={vehicle} rejected={error?.code === 'bad_vehicle'} />}
      <AvoidList value={chosenAvoid} profile={profile} />
      {!known ? (
        <State icon={RouteOff} title={t.route.noProfile} text={t.route.noProfileText} />
      ) : !ready ? (
        <div className="section">
          <p className="muted hint">{t.route.emptyText}</p>
        </div>
      ) : error ? (
        ['no_routing_data', 'no_border_route'].includes(error.code) ? (
          <State icon={RouteOff} {...explain(error)} />
        ) : error instanceof ApiError && NO_ROUTE.has(error.code) ? (
          <State
            icon={RouteOff}
            title={error.code === 'outside_coverage' ? t.errors.outside : t.route.none}
            text={error.code === 'outside_coverage' ? undefined : truck ? t.route.noneTruckText : t.route.noneText}
          />
        ) : error.code === 'timeout' ? (
          <State icon={Clock} tone="error" title={t.route.slow} text={t.route.slowText} action={<Button onClick={reload}>{t.app.retry}</Button>} />
        ) : (
          <Failure error={error} retry={reload} />
        )
      ) : !chosen ? (
        <div className="pad stack" role="status" aria-label={t.app.loading}>
          <Skeleton height={56} />
          <Skeleton width="70%" />
          <Skeleton width="85%" />
        </div>
      ) : (
        <div aria-busy={loading} className="routes">
          <Options routes={routes} chosen={chosen} />
          <div className="pad stack">
            <Button
              variant="primary"
              icon={Navigation}
              block
              disabled={loading || !isSecureContext || !navigator.geolocation}
              onClick={() =>
                start(
                  { dataset: dataset!.id, profile, avoid, ...(truck && { vehicle }) },
                  chosen,
                  points.map((position, i) => ({ position, letter: letter(i), name: nameOf(i) })),
                )
              }
            >
              {t.follow[START[profile]]}
            </Button>
            {!isSecureContext ? <Note tone="warning">{t.follow.insecure}</Note> : !navigator.geolocation && <Note tone="warning">{t.follow.noDevice}</Note>}
          </div>
          <div className="pad stack">
            <Note>{truck ? `${t.route.noTrafficTruck}. ${t.route.vehicle.caution}` : profile === 'car' ? t.route.noTraffic : chosen.relief ? t.route.reliefFoot : t.route.noReliefFoot}</Note>
            {data?.crossings?.map((c, i) => <Border key={i} {...c} />)}
            {data?.waypoints.map((w, i) => w.distance > 60 && <OffRoad key={i} index={i} metres={w.distance} />)}
          </div>
          <div className="pad">
            <Direction id="route-way" lines={way} order={21} />
          </div>
          {chosen.elevation && <Elevation profile={chosen.elevation} geometry={chosen.geometry} />}
          <Steps route={chosen} active={step} names={via.map((_, i) => nameOf(i))} onStep={setStep} />
          <div className="pad">
            <Button
              icon={Download}
              block
              onClick={() => {
                const title = t.route.leg(nameOf(0), nameOf(via.length - 1));
                const geometry = { type: 'LineString' as const, coordinates: chosen.geometry };
                download(
                  `${title}.gpx`,
                  writeGeoFile({ type: 'FeatureCollection', features: [{ type: 'Feature', properties: { name: title }, geometry }] }, 'gpx', title),
                  'application/gpx+xml',
                );
              }}
            >
              {t.route.gpx}
            </Button>
          </div>
        </div>
      )}
    </Sheet>
  );
}

/** Roads are joined over a border, but nobody has said that it may be crossed there. */
function Border({ from, to, checkpoint }: { from: string; to: string; checkpoint: boolean }) {
  const t = useT();
  const lang = useLang();
  const info = useWorld();
  const name = (id: string) => nameIn(info?.members.find((m) => m.id === id)?.names, lang, id);
  return (
    <Note tone={checkpoint ? undefined : 'warning'}>
      <b>{t.world.crossing(name(from), name(to))}</b>. {checkpoint ? t.world.checkpoint : t.world.noCheckpoint}
    </Note>
  );
}

function OffRoad({ index, metres }: { index: number; metres: number }) {
  const t = useT();
  const f = useFormat();
  return <Note tone="warning">{t.route.offRoad(letter(index), f.distance(metres))}</Note>;
}

function AvoidList({ value, profile }: { value: Avoid[]; profile: Profile }) {
  const t = useT();
  return (
    <div className="section">
      <h3>{t.route.avoid}</h3>
      <div className="tiles" role="group" aria-label={t.route.avoid}>
        {AVOID.map((a) => {
          const possible = avoidable(profile, [a]).length > 0;
          const on = value.includes(a);
          return (
            <ToggleTile
              key={a}
              label={t.route[a]}
              checked={on && possible}
              disabled={!possible}
              onChange={() => refine({ avoid: on ? value.filter((x) => x !== a) : [...value, a], alt: 0 })}
            />
          );
        })}
      </div>
    </div>
  );
}

function Options({ routes, chosen }: { routes: Route[]; chosen: Route }) {
  const t = useT();
  const f = useFormat();
  const best = Math.min(...routes.map((r) => r.duration));
  return (
    <div className="options" role="radiogroup" aria-label={t.route.options}>
      {routes.map((r, i) => {
        // The difference of the rounded times on show, or 11 and 13 min could be "3 min" apart.
        const extra = 60 * (Math.round(r.duration / 60) - Math.round(best / 60));
        return (
          <button key={i} type="button" role="radio" className="option" aria-checked={r === chosen} onClick={() => refine({ alt: i })}>
            <strong className="jm-num">{f.duration(r.duration)}</strong>
            <span className="jm-num">{f.distance(r.distance)}</span>
            {routes.length > 1 && <span className="muted">{r.duration === best ? t.route.best : extra === 0 ? t.route.sameTime : t.route.slower(f.duration(extra))}</span>}
          </button>
        );
      })}
    </div>
  );
}

export function stepIcon(s: Step): LucideIcon {
  if (s.maneuver === 'arrive') return Flag;
  if (s.maneuver === 'roundabout') return RefreshCw;
  if (s.maneuver === 'uturn') return Undo2;
  if (s.maneuver === 'merge') return Merge;
  switch (s.modifier) {
    case 'left':
      return CornerUpLeft;
    case 'right':
      return CornerUpRight;
    case 'slight_left':
      return MoveUpLeft;
    case 'slight_right':
      return MoveUpRight;
    case 'sharp_left':
      return Undo2;
    case 'sharp_right':
      return RotateCcw;
    default:
      return ArrowUp;
  }
}

function Steps({ route, active, names, onStep }: { route: Route; active: Step | null; names: string[]; onStep(s: Step | null): void }) {
  const t = useT();
  const f = useFormat();
  const map = useMap();
  return (
    <div className="section">
      <div className="section__head">
        <h3>{t.route.steps}</h3>
        {active && (
          <Button
            variant="ghost"
            onClick={() => {
              onStep(null);
              map?.fitBounds(route.bbox, { padding: framing(56) });
            }}
          >
            {t.route.overview}
          </Button>
        )}
      </div>
      {route.legs.map((leg, i) => (
        <div key={i}>
          {route.legs.length > 1 && (
            <p className="leg">
              <span>{t.route.leg(names[i] ?? '', names[i + 1] ?? '')}</span>
              <span className="muted jm-num">
                {f.duration(leg.duration)}, {f.distance(leg.distance)}
              </span>
            </p>
          )}
          <ol className="steps list--bleed">
            {leg.steps.map((s, k) => {
              const Icon = stepIcon(s);
              return (
                <li key={k}>
                  <button
                    type="button"
                    className="row"
                    aria-current={s === active ? 'step' : undefined}
                    onClick={() => {
                      onStep(s);
                      if (map) fly(s.position, Math.max(16, map.camera().zoom));
                    }}
                  >
                    <Icon size={20} aria-hidden />
                    <span className="row__text">
                      <span className="row__title row__title--wrap">{s.instruction}</span>
                    </span>
                    {s.distance > 0 && <span className="row__side jm-num">{f.distance(s.distance)}</span>}
                  </button>
                </li>
              );
            })}
          </ol>
        </div>
      ))}
    </div>
  );
}

/** Reordering by dragging the letter, with the keyboard as an equal way. */
function useReorder(via: (LngLat | null)[], commit: (v: (LngLat | null)[]) => void) {
  const list = useRef<HTMLOListElement>(null);
  const [state, setState] = useState<{ from: number; to: number; offset: number; height: number } | null>(null);
  const [say, setSay] = useState<{ from: number; to: number } | null>(null);
  const moveBy = useCallback(
    (from: number, to: number) => {
      commit(reorder(via, from, to));
      setSay({ from, to });
      requestAnimationFrame(() => list.current?.querySelectorAll<HTMLElement>('.via__grip')[to]?.focus());
    },
    [via, commit],
  );
  const grip = (e: PointerEvent, from: number) => {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    const height = (el.closest('li')?.offsetHeight ?? 44) + 8;
    const y0 = e.clientY;
    let to = from;
    el.setPointerCapture(e.pointerId);
    const move = (m: globalThis.PointerEvent) => {
      const dy = m.clientY - y0;
      to = Math.max(0, Math.min(via.length - 1, from + Math.round(dy / height)));
      setState({ from, to, offset: dy, height });
    };
    const end = (m: globalThis.PointerEvent) => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', end);
      el.removeEventListener('pointercancel', end);
      setState(null);
      if (m.type === 'pointerup' && to !== from) commit(reorder(via, from, to));
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', end);
    el.addEventListener('pointercancel', end);
  };
  const shiftOf = (i: number) => {
    if (!state) return 0;
    const { from, to, height } = state;
    if (i > from && i <= to) return -height;
    if (i < from && i >= to) return height;
    return 0;
  };
  return { list, dragging: state?.from ?? null, offset: state?.offset ?? 0, shiftOf, grip, say, moveBy };
}
