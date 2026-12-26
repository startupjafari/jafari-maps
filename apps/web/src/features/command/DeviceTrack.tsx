import type { LngLat, Marker, Overlay } from '@jafari/maps';
import { Button, IconButton, Note, Range, Segmented, State } from '@jafari/maps-ui';
import { ArrowLeft, Pause, Play, Route, RotateCcw, Scan } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { exact, relative } from '../../lib/freshness';
import { boundsOf } from '../../lib/geo';
import { framing, inView, reveal, useMap, useMapColors, useOverlay } from '../../map/controller';
import { Direction } from '../analytics/Direction';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { command, serverNow, useWords } from './store';
import { advance, getTrack, placeAt, type Playing, type Track } from './tracks';

const PERIODS = { h1: 3_600_000, h6: 21_600_000, d1: 86_400_000, d7: 604_800_000 } as const;
type Period = keyof typeof PERIODS;

/** Where one device was: a line only between points that came, and the mark that goes along it. */
export function DeviceTrack({ device }: { device: { id: string; name: string; last: number | null } }) {
  const w = useWords();
  const c = w.track;
  const t = useT();
  const lang = useLang();
  const [period, setPeriod] = useState<Period>('d1');
  // The track ends where it ended when it was opened: it must not be loaded anew under the hand on the slider.
  const [last] = useState(device.last);
  const { data, error, reload } = useLoad(last === null ? null : `track ${device.id} ${period}`, (s) => getTrack(device.id, last! - PERIODS[period], last! + 1000, s));
  return (
    <>
      <div className="command__head">
        <IconButton label={t.app.back} icon={ArrowLeft} onClick={() => command.set({ device: null })} />
        <h3>{device.name || device.id}</h3>
      </div>
      {last === null ? (
        <State icon={Route} title={c.noTrack} />
      ) : (
        <>
          <div className="pad stack stack--tight">
            <span className="jm-field__label">{c.period}</span>
            <Segmented<Period> label={c.period} value={period} options={(Object.keys(PERIODS) as Period[]).map((p) => ({ value: p, label: c.periods[p] }))} onChange={setPeriod} />
            <p className="muted small">{w.devices.last(`${exact(last, lang)} (${relative(last, t, lang, serverNow())})`)}</p>
          </div>
          {error ? (
            <Failure error={error} retry={reload} />
          ) : !data ? (
            <ListSkeleton rows={3} />
          ) : !data.segments.length ? (
            <State icon={Route} title={c.empty} />
          ) : (
            <Player key={`${device.id} ${period}`} track={data} name={device.name || device.id} />
          )}
        </>
      )}
    </>
  );
}

const SPEEDS = ['1', '10', '60', '300'] as const;
type Speed = (typeof SPEEDS)[number];

export function Player({ track, name }: { track: Track; name: string }) {
  const w = useWords();
  const c = w.track;
  const lang = useLang();
  const f = useFormat();
  const map = useMap();
  const colors = useMapColors();
  const { segments } = track;
  const [start, end] = [segments[0]![0]!.at, segments.at(-1)!.at(-1)!.at];
  const [t, setT] = useState(end);
  const [on, setOn] = useState(false);
  const [speed, setSpeed] = useState<Speed>('60');
  const state = useRef<Playing>({ t: end, wait: 0, done: true });
  const marker = useRef<Marker | null>(null);

  const points = useMemo(() => segments.flat().map((p) => p.position), [segments]);
  const whole = () => {
    const box = boundsOf(points);
    if (box) map?.fitBounds(box, { padding: framing(48), maxZoom: 16 });
  };
  useEffect(whole, [map, points]);

  const lines = useMemo(() => segments.filter((s) => s.length > 1).map((s) => unwrap(s.map((p) => p.position))), [segments]);
  // The ends of the segments: between them nothing is known. A lone point is a dot too.
  const ends = useMemo(() => segments.flatMap((s) => (s.length > 1 ? [s[0]!.position, s.at(-1)!.position] : [s[0]!.position])), [segments]);
  useOverlay('command/track', useMemo((): Overlay | null => (lines.length ? { type: 'line', coordinates: lines, color: colors.route, width: 5, order: 32, outline: { color: colors.casing, width: 2 } } : null), [lines, colors]));
  useOverlay('command/ends', useMemo((): Overlay => ({ type: 'points', coordinates: ends, color: colors.route, width: 9, order: 33, outline: { color: colors.casing, width: 2 } }), [ends, colors]));

  // The mark is moved past React: sixty times a second is for the map, ten for the words.
  useEffect(() => {
    if (!map) return;
    const el = document.createElement('div');
    el.className = 'pin pin--track';
    el.setAttribute('role', 'img');
    el.setAttribute('aria-label', name);
    el.append(document.createElement('span'));
    const m = map.addMarker({ position: placeAt(segments, state.current.t)!.position, element: el, anchor: 'center' });
    marker.current = m;
    return () => {
      marker.current = null;
      m.remove();
    };
  }, [map, segments, name]);
  const put = (p: Playing) => {
    state.current = p;
    const at = placeAt(segments, p.t);
    if (at) marker.current?.setPosition(at.position);
    return at;
  };
  useEffect(() => {
    if (!on) return;
    let [frame, last, told] = [0, performance.now(), 0];
    const step = (now: number) => {
      // A page out of sight gets no frames: what passed meanwhile is not shown at once.
      const p = advance(segments, state.current, Math.min(now - last, 100), Number(speed));
      last = now;
      const at = put(p);
      if (now - told > 100 || p.done) {
        told = now;
        setT(p.t);
        if (at && !inView(at.position)) reveal(at.position);
      }
      if (p.done) return setOn(false);
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [on, speed, segments]);

  const seek = (v: number) => {
    put({ t: v, wait: 0, done: v >= end });
    setT(v);
  };
  const toggle = () => {
    if (!on && state.current.done) seek(start);
    setOn(!on);
  };
  const at = placeAt(segments, t)!;
  return (
    <>
      <div className="section">
        {end > start && (
          <>
            <Range label={c.moment} min={start} max={end} step={1000} value={t} text={exact(t, lang)} onChange={seek} />
            {/* Its height is kept: the button under it must not jump away. */}
            <p className="muted small jm-num command__silent">
              {at.silent ? c.silent(f.duration((at.silent.until - at.silent.since) / 1000)) : at.fix.speed === null ? c.noSpeed : `${f.number(at.fix.speed * 3.6)}\u00A0${c.kmh}`}
            </p>
            <div className="tiles">
              <Button variant="primary" icon={on ? Pause : Play} onClick={toggle}>
                {on ? c.pause : c.play}
              </Button>
              <Button icon={RotateCcw} onClick={() => seek(start)}>
                {c.again}
              </Button>
            </div>
            <div className="stack stack--tight">
              <span className="jm-field__label">{c.speed}</span>
              <Segmented<Speed> label={c.speed} value={speed} options={SPEEDS.map((s) => ({ value: s, label: c.times(Number(s)) }))} onChange={setSpeed} />
            </div>
          </>
        )}
        {lines.length > 0 && <Direction id="command/way" lines={lines} order={32} />}
        <Button icon={Scan} onClick={whole}>
          {c.whole}
        </Button>
      </div>
      <div className="section">
        <p className="small jm-num">
          {c.summary(track.points, segments.length)}. {track.step > 1 && c.thinned(track.step)}
        </p>
        {track.more && <Note tone="warning">{c.more}</Note>}
        <p className="muted small">{c.honest}</p>
      </div>
    </>
  );
}

/** A line over the 180th meridian goes on past it, not back round the earth. */
function unwrap(line: readonly LngLat[]): LngLat[] {
  let turn = 0;
  return line.map((p, i) => {
    const before = line[i - 1];
    if (before && Math.abs(p[0] - before[0]) > 180) turn += p[0] < before[0] ? 360 : -360;
    return [p[0] + turn, p[1]];
  });
}
