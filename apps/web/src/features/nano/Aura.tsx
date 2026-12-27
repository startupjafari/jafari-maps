import type { LngLat } from '@jafari/maps';
import { type CSSProperties, useEffect } from 'react';
import { useMap } from '../../map/controller';
import { useNano } from './store';
import './aura.css';

const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

/** The light round the screen: calm while it waits, quick while it thinks, away while the map is looked at. */
export function Aura() {
  return (
    <div className="aura" aria-hidden>
      <i />
      <i />
    </div>
  );
}

/** One flash as the camera comes to a place. */
export function Flash() {
  const lit = useNano((s) => (s.phase === 'show' && s.there ? s.index + 1 : 0));
  return lit ? <span key={lit} className="aura__flash" aria-hidden /> : null;
}

export const Orb = () => <span className="orb" aria-hidden />;

/** A name that comes word by word. */
export function Rise({ text }: { text: string }) {
  return (
    <span key={text} className="rise">
      {text.split(/(?<=\s)/).map((w, i) => (
        <span key={i} style={{ '--i': Math.min(i, 12) } as CSSProperties}>{w}</span>
      ))}
    </span>
  );
}

/** The words go up from the line to where the planet is, and a wave goes out from the button. */
export function launch(text: string, line: Element | null | undefined) {
  if (!line || still() || !document.body.animate) return;
  const from = line.getBoundingClientRect();
  const words = Object.assign(document.createElement('span'), { className: 'nano-flight', textContent: text });
  const wave = Object.assign(document.createElement('span'), { className: 'nano-wave' });
  for (const e of [words, wave]) e.setAttribute('aria-hidden', 'true');
  document.body.append(words, wave);
  const [x, y] = [from.left + 58, from.top + 18];
  const to = [(innerWidth - words.offsetWidth * 0.5) / 2, innerHeight * 0.42] as const;
  words.animate(
    [
      { transform: `translate(${x}px, ${y}px)`, opacity: 1 },
      { transform: `translate(${(x + to[0]) / 2}px, ${y - (y - to[1]) * 0.7}px) scale(0.9)`, opacity: 1, offset: 0.55 },
      { transform: `translate(${to[0]}px, ${to[1]}px) scale(0.35)`, opacity: 0 },
    ],
    { duration: 620, easing: 'cubic-bezier(0.5, 0, 0.2, 1)', fill: 'both' },
  ).finished.finally(() => words.remove()).catch(() => {});
  Object.assign(wave.style, { left: `${from.right - 80}px`, top: `${from.top + from.height / 2}px` });
  wave.animate([{ transform: 'scale(0.3)', opacity: 1 }, { transform: `scale(${Math.max(innerWidth, 900) / 42})`, opacity: 0 }], { duration: 1000, easing: 'cubic-bezier(0.16, 1, 0.3, 1)', fill: 'both' }).finished.finally(() => wave.remove()).catch(() => {});
}

/** A light on the ground where the camera leads to. */
export function useBeacon(at: LngLat | null) {
  const map = useMap();
  const [lon, lat] = at ?? [];
  useEffect(() => {
    if (!map || lon === undefined || lat === undefined) return;
    const element = document.createElement('span');
    element.className = 'nano__beacon';
    element.setAttribute('aria-hidden', 'true');
    for (const part of ['i', 'b', 'b']) element.append(document.createElement(part));
    const marker = map.addMarker({ position: [lon, lat], element, anchor: 'center' });
    return () => marker.remove();
  }, [map, lon, lat]);
}
