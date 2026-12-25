import { Mark } from '@jafari/maps-ui';
import { useEffect, useState } from 'react';
import { useT } from '../../i18n';
import './veil.css';

/** Contour lines of a hill that is nowhere: the farther out, the smoother. */
const LINES = Array.from({ length: 9 }, (_, i) => {
  const r = 46 + i * 34 + i * i * 2.4;
  const at = (k: number) => {
    const a = (k / 72) * 2 * Math.PI;
    const d = r * (1 + 0.1 * Math.sin(2 * a + 0.6 + i * 0.16) + 0.055 * Math.sin(3 * a + 2.1 - i * 0.22) + 0.02 * Math.sin(5 * a + i * 0.5));
    return `${(400 + d * 1.12 * Math.cos(a)).toFixed(1)} ${(400 + d * 0.9 * Math.sin(a)).toFixed(1)}`;
  };
  return `M${Array.from({ length: 72 }, (_, k) => at(k)).join('L')}Z`;
});

/** What is seen while the map draws its first picture. It then melts away over the map instead of vanishing. */
export function Veil({ done }: { done: boolean }) {
  const t = useT();
  const [gone, setGone] = useState(done);
  useEffect(() => {
    if (!done) return setGone(false);
    const timer = setTimeout(() => setGone(true), 320);
    return () => clearTimeout(timer);
  }, [done]);
  if (done && gone) return null;
  return (
    <div className="veil" role="status" data-done={done || undefined}>
      <svg className="veil__hill" viewBox="0 0 800 800" aria-hidden="true">
        {LINES.map((d, i) => (
          <path key={i} d={d} style={{ animationDelay: `${i * 0.16}s` }} />
        ))}
      </svg>
      <span className="veil__pin">
        <Mark size={44} />
      </span>
      <span className="veil__text">{t.map.drawing}</span>
    </div>
  );
}
