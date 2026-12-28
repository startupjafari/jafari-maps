import { Button, IconButton, Note, Range, Switch, TextField } from '@jafari/maps-ui';
import { ChevronLeft, ChevronRight, Pause, Play, TimerReset } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { date } from '../../i18n/plural';
import { go, refine, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';
import { Sheet } from '../Sheet';
import { useBody, useWords } from './body';
import { momentNow, useMoment } from './moment';
import { able, useBodyMap } from './sdk';
import { SkyHere } from './SkyHere';
import { useSunShines } from './SunOnBody';

const [HOUR, DAY] = [3_600_000, 86_400_000];
/** Two weeks to both sides: one day and one night of the Moon. */
const REACH = 15 * DAY;
/** While it plays an hour goes by this fast, ms of the wall. */
const PACE = 90;

const local = (ms: number) => new Date(ms - new Date(ms).getTimezoneOffset() * 60_000).toISOString();

/** Which moment the Sun and the Earth stand for. */
export default function TimeSheet({ onClose }: { onClose(): void }) {
  const c = useWords();
  const lang = useLang();
  const map = useBodyMap();
  const { ephemeris } = useBody();
  const now = useMoment();
  const chosen = useNav((n) => n.time);
  const { shines, data } = useSunShines();
  const [playing, setPlaying] = useState(false);
  // The slider keeps its span while it is dragged.
  const [middle, setMiddle] = useState(now);
  useEffect(() => {
    if (Math.abs(now - middle) > REACH) setMiddle(now);
  }, [now, middle]);
  const at = useStore(cameraStore, (x) => `${x.center[0].toFixed(1)} ${x.center[1].toFixed(1)}`).split(' ').map(Number) as [number, number];
  const set = (ms: number) => Number.isFinite(ms) && refine({ time: Math.round(ms / 60_000) * 60_000 });
  const move = (ms: number) => (setPlaying(false), set(momentNow() + ms));

  const last = useRef(0);
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    last.current = performance.now();
    const step = (t: number) => {
      frame = requestAnimationFrame(step);
      if (t - last.current < PACE || document.hidden) return;
      last.current = t;
      const next = momentNow() + HOUR;
      // Where the tables end there is nothing to show.
      if (ephemeris && next > ephemeris.to) return setPlaying(false);
      set(next);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [playing, ephemeris]);

  const [day, hour] = [local(now).slice(0, 10), local(now).slice(11, 16)];
  const lit = !!able(map, 'setSunVector');
  return (
    <Sheet id="time" title={c.time.title} onClose={onClose}>
      <div className="section">
        <h3>{c.time.moment}</h3>
        <div className="when">
          <TextField type="date" label={c.time.date} value={day} onChange={(e) => e.target.value && (setPlaying(false), set(new Date(`${e.target.value}T${hour}`).getTime()))} />
          <TextField type="time" label={c.time.hour} value={hour} onChange={(e) => e.target.value && (setPlaying(false), set(new Date(`${day}T${e.target.value}`).getTime()))} />
        </div>
        <div className="when__steps">
          <IconButton label={c.time.dayBack} icon={ChevronLeft} onClick={() => move(-DAY)} />
          <Button icon={playing ? Pause : Play} disabled={!ephemeris} onClick={() => setPlaying(!playing)}>
            {playing ? c.time.pause : c.time.play}
          </Button>
          <IconButton label={c.time.dayOn} icon={ChevronRight} onClick={() => move(DAY)} />
        </div>
        <Range label={c.time.slide} value={Math.round((now - middle) / HOUR)} min={-REACH / HOUR} max={REACH / HOUR} step={1} text={date(lang, now, true)} onChange={(v) => (setPlaying(false), set(middle + v * HOUR))} />
        <Button icon={TimerReset} disabled={typeof chosen !== 'number'} onClick={() => (setPlaying(false), go({ time: null }), setMiddle(Date.now()))}>
          {c.time.now}
        </Button>
        <p className="muted small">{c.time.zone}</p>
      </div>
      {lit && (
        <div className="section">
          <Switch label={c.time.light} hint={c.time.lightHint} checked={chosen !== 'off'} onChange={(on) => (setPlaying(false), refine({ time: on ? null : 'off' }))} />
          {data && !shines && chosen !== 'off' && <Note>{c.time.data}</Note>}
        </div>
      )}
      <SkyHere at={at} bare />
      <div className="section">
        <p className="muted small">
          {c.time.centre}
          {ephemeris && ` ${c.time.span(date(lang, ephemeris.from), date(lang, ephemeris.to))}`}
        </p>
      </div>
    </Sheet>
  );
}
