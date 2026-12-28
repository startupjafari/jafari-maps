import type { Overlay } from '@jafari/maps';
import { Button, Note, State } from '@jafari/maps-ui';
import { Flag, LocateFixed, LocateOff, Navigation, Volume2, VolumeX } from 'lucide-react';
import { useEffect, useMemo, useRef } from 'react';
import { useLang, useT } from '../../i18n';
import { roadDict } from '../../i18n/nano-road';
import type { Step } from '../../lib/api';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { formatCoords } from '../../lib/geo';
import { go, useNav } from '../../lib/nav';
import { glide, type PinSpec, useMap, useMapColors, useOverlay, usePins } from '../../map/controller';
import { useMe } from '../../map/me';
import { Sheet } from '../Sheet';
import { useVoice } from '../nano/voice-speak';
import { holdCamera, stop, useTrip, watch } from './follow';
import { stepIcon } from './RouteSheet';
import { followTrip, setGuided, useGuided } from './spoken';

/** The manoeuvre ahead and the one after it. */
function useAhead(): { next: Step | null; then: Step | null; metres: number } {
  const trip = useTrip((x) => x)!;
  const steps = useMemo(() => trip.route.legs.flatMap((l) => l.steps), [trip.route]);
  const p = trip.progress;
  if (!p) return { next: steps[0] ?? null, then: null, metres: 0 };
  const k = trip.route.legs.slice(0, p.leg).reduce((s, l) => s + l.steps.length, 0) + p.step;
  // A new leg begins where the last one ended: its "depart" is no manoeuvre.
  const ahead = steps.slice(k + 1).filter((s) => s.maneuver !== 'depart');
  return { next: ahead[0] ?? null, then: ahead[1] ?? null, metres: p.stepLeft };
}

/** The route sheet while the trip lasts. */
export function Guide({ onClose }: { onClose(): void }) {
  const t = useT();
  const f = useFormat();
  const d = t.follow;
  const trip = useTrip((x) => x)!;
  const { next, then, metres } = useAhead();
  const w = roadDict[useLang()].spoken;
  const aloud = useGuided();
  const speaks = useVoice((v) => v.speak.length > 0) || !!globalThis.speechSynthesis;
  const { progress: p, signal, detour } = trip;
  if (trip.arrived)
    return (
      <Sheet id="arrived" title={d.arrived} heading={<p className="muted">{trip.points.at(-1)!.name}</p>} onClose={onClose}>
        <State icon={Flag} title={d.arrived} action={<Button variant="primary" onClick={stop}>{d.done}</Button>} />
      </Sheet>
    );
  const Icon = next ? stepIcon(next) : Flag;
  // Where on the route we are is not known in these states: old numbers would be a lie.
  const blind = signal === 'waiting' || signal === 'rough' || signal === 'lost' || signal === 'denied';
  return (
    <Sheet
      id="follow"
      title={d.title}
      heading={
        p && (
          <p className="jm-num">
            <b>{f.duration(p.durationLeft)}</b>, {f.distance(p.distanceLeft)} {d.left}
          </p>
        )
      }
      onClose={onClose}
    >
      <div className="guide">
        <div className="guide__next">
          {signal === 'denied' ? (
            <State icon={LocateOff} tone="error" title={d.denied} text={d.deniedText} action={<Button onClick={watch}>{t.app.retry}</Button>} />
          ) : signal === 'waiting' ? (
            <State icon={LocateFixed} title={d.waiting} text={d.waitingText} />
          ) : (
            !blind &&
            next && (
              <div className="ahead" data-stale={signal !== 'ok' || p?.status === 'off_route' || undefined}>
                <Icon size={36} aria-hidden />
                <strong className="jm-num">{metres < 10 ? d.now : f.distance(metres)}</strong>
                <p aria-live="polite">{next.instruction}</p>
                {then && <p className="muted small">{d.then(then.instruction)}</p>}
              </div>
            )
          )}
          <div role="status" className="stack">
            {signal === 'rough' && <Note tone="warning">{d.rough(f.distance(trip.accuracy))}</Note>}
            {signal === 'silent' && <Note tone="warning">{d.silent}</Note>}
            {signal === 'lost' && <Note tone="warning">{d.lost}</Note>}
            {!blind && detour && (
              <Note tone="warning">
                {detour === 'asking'
                  ? d.rebuilding
                  : detour.code === 'offline'
                    ? d.offline
                    : detour.code === 'outside_coverage'
                      ? d.outside
                      : detour.code === 'no_route' || detour.code === 'point_too_far'
                        ? d.none
                        : d.failed(detour.code === 'timeout' ? t.route.slow : explain(detour).title)}
              </Note>
            )}
          </div>
        </div>
        {trip.ask.profile === 'truck' && <Note>{d.caution}</Note>}
        <div className="actions">
          {!trip.camera && !blind && (
            <Button icon={LocateFixed} onClick={() => holdCamera(true)}>
              {d.recentre}
            </Button>
          )}
          {speaks && (
            <Button icon={aloud ? VolumeX : Volume2} aria-pressed={aloud} onClick={() => setGuided(!aloud)}>
              {aloud ? w.mute : w.on}
            </Button>
          )}
          <Button variant="danger" onClick={stop}>
            {d.stop}
          </Button>
        </div>
      </div>
    </Sheet>
  );
}

/** The line, the goals and the camera; and the way back to the sheet when something else is open. */
export function TripOnMap() {
  const t = useT();
  const f = useFormat();
  const map = useMap();
  const colors = useMapColors();
  const trip = useTrip((x) => x);
  const panel = useNav((n) => n.panel);
  const me = useMe((s) => s.position);
  const route = trip?.route;
  const points = trip?.points;
  useOverlay(
    'trip',
    useMemo((): Overlay | null => (route ? { type: 'line', coordinates: route.geometry, color: colors.route, width: 7, order: 21, outline: { color: colors.casing, width: 2 } } : null), [route, colors]),
  );
  usePins(
    useMemo(
      (): PinSpec[] =>
        (points ?? []).flatMap(({ position, letter, name }) => (letter ? [{ key: `goal-${letter}`, position, kind: 'pin' as const, text: letter, label: `${t.route.point(letter)}: ${name || formatCoords(position)}` }] : [])),
      [points, t],
    ),
  );

  useEffect(followTrip, []);
  const camera = trip?.camera ?? false;
  const known = trip?.signal === 'ok';
  const foot = trip?.ask.profile === 'foot';
  const near = useRef(false);
  useEffect(() => {
    if (!map || !camera || !known || !me) return;
    // Near enough to read the street at the start; after that the scale is the person's.
    glide(me, near.current ? undefined : Math.max(foot ? 17 : 16, map.camera().zoom));
    near.current = true;
  }, [map, camera, known, me, foot]);
  // Looking at something else: the map must not be pulled away from it.
  useEffect(() => {
    if (panel && panel !== 'route') holdCamera(false);
  }, [panel]);
  useEffect(() => {
    const el = document.getElementById('map');
    if (!el) return;
    let from: PointerEvent | null = null;
    const down = (e: PointerEvent) => void (from = e);
    const up = () => void (from = null);
    const move = (e: PointerEvent) => from && Math.hypot(e.clientX - from.clientX, e.clientY - from.clientY) > 8 && holdCamera(false);
    const key = (e: KeyboardEvent) => e.key.startsWith('Arrow') && holdCamera(false);
    // Capture: the engine keeps some of these to itself.
    el.addEventListener('pointerdown', down, true);
    el.addEventListener('pointermove', move, true);
    addEventListener('pointerup', up, true);
    addEventListener('pointercancel', up, true);
    el.addEventListener('keydown', key, true);
    return () => {
      el.removeEventListener('pointerdown', down, true);
      el.removeEventListener('pointermove', move, true);
      removeEventListener('pointerup', up, true);
      removeEventListener('pointercancel', up, true);
      el.removeEventListener('keydown', key, true);
    };
  }, []);

  if (!trip || panel === 'route') return null;
  const p = trip.progress;
  return (
    <button type="button" className="trip" onClick={() => go({ panel: 'route' })}>
      <Navigation size={18} aria-hidden />
      <span className="jm-sr">{t.follow.open}: </span>
      <span className="jm-num">{trip.arrived ? t.follow.arrived : p && trip.signal === 'ok' ? `${f.duration(p.durationLeft)}, ${f.distance(p.distanceLeft)}` : t.follow.title}</span>
    </button>
  );
}
