import { IconButton } from '@jafari/maps-ui';
import { Pause, Play, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { tourDict } from '../../i18n/tour';
import { useFormat } from '../../lib/format';
import { pauseShow, stopShow, usePlaying } from './store';
import './tour.css';

/** The buttons fade when nobody touches anything, ms. */
const QUIET = 3500;

export default function TourOnMap() {
  const now = usePlaying();
  return now ? <Bar scenes={now.scenes} index={now.index} paused={now.paused} /> : null;
}

/** All that is over the map during a show, besides whose data it is. */
function Bar({ scenes, index, paused }: NonNullable<ReturnType<typeof usePlaying>>) {
  const c = tourDict[useLang()];
  const f = useFormat();
  const first = useRef<HTMLButtonElement>(null);
  const [quiet, setQuiet] = useState(false);
  const state = useRef(paused);
  state.current = paused;

  useEffect(() => {
    const before = document.activeElement;
    first.current?.focus({ preventScroll: true });
    let whole = false;
    const onFull = () => {
      // The browser takes Escape for itself: leaving the full screen is the end.
      if (document.fullscreenElement) whole = true;
      else if (whole) stopShow();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === 'Escape') stopShow();
      else if (e.key === ' ' && !(e.target instanceof HTMLButtonElement)) pauseShow(!state.current);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    document.addEventListener('fullscreenchange', onFull);
    addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('fullscreenchange', onFull);
      removeEventListener('keydown', onKey, true);
      // The sheet is seen again only after this.
      requestAnimationFrame(() => before instanceof HTMLElement && before.isConnected && before.focus({ preventScroll: true }));
    };
  }, []);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const wake = () => {
      setQuiet(false);
      clearTimeout(timer);
      timer = setTimeout(() => setQuiet(true), QUIET);
    };
    wake();
    const on = ['pointermove', 'pointerdown', 'keydown'] as const;
    for (const e of on) addEventListener(e, wake);
    return () => {
      clearTimeout(timer);
      for (const e of on) removeEventListener(e, wake);
    };
  }, []);

  const s = scenes[index];
  return (
    <section className="show" aria-label={c.bar} data-quiet={(quiet && !paused) || undefined}>
      <p className="show__name" role="status">
        <strong>{s?.name}</strong>
        {scenes.length > 1 && <span className="muted jm-num">{c.of(f.number(index + 1), f.number(scenes.length))}</span>}
      </p>
      <span className="show__buttons">
        <IconButton ref={first} label={paused ? c.resume : c.pause} icon={paused ? Play : Pause} onClick={() => pauseShow(!paused)} />
        <IconButton label={c.stop} hint="Esc" icon={X} onClick={stopShow} />
      </span>
    </section>
  );
}
