import { Mark } from '@jafari/maps-ui';
import { useEffect, useRef, useState } from 'react';
import { useT } from '../../i18n';
import { spinGlobe } from './globe';
import './veil.css';

/** What is seen while the map draws its first picture: the Earth, turning. It then melts away over the map instead of vanishing. */
export function Veil({ done }: { done: boolean }) {
  const t = useT();
  const globe = useRef<HTMLCanvasElement>(null);
  const [gone, setGone] = useState(done);
  const shown = !(done && gone);
  useEffect(() => {
    if (!done) return setGone(false);
    const timer = setTimeout(() => setGone(true), 320);
    return () => clearTimeout(timer);
  }, [done]);
  useEffect(() => {
    if (shown && globe.current) return spinGlobe(globe.current, matchMedia('(prefers-reduced-motion: reduce)').matches);
  }, [shown]);
  if (!shown) return null;
  return (
    <div className="veil" role="status" data-done={done || undefined}>
      <canvas ref={globe} className="veil__globe" aria-hidden="true" />
      <span className="veil__text">
        <Mark size={20} />
        {t.map.drawing}
      </span>
    </div>
  );
}
