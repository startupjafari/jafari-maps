import type { JafariMap } from '@jafari/maps';
import { MapPin } from 'lucide-react';
import { type CSSProperties, useEffect, useRef } from 'react';
import { useLang } from '../../i18n';
import { nanoDict } from '../../i18n/nano';
import { filmDict } from '../../i18n/nano-film';
import { isPhone } from '../../lib/media';
import { mapArea, useMap } from '../../map/controller';
import { Rise } from './Aura';
import { useFilm } from './film-store';
import { taken } from './room';
import { nano, useNano } from './store';
import { type Swarm, swarmOn } from './swarm';
import './waiting.css';

/** The disc of the planet on the screen, px; `null`: the camera is so near that its edge is not seen. */
export function discOf(map: Pick<JafariMap, 'camera' | 'project' | 'unproject'>, width: number, height: number): { x: number; y: number; r: number } | null {
  const [x, y] = map.project(map.camera().center);
  // Beside the planet the nearest ground is its edge.
  const edge = map.project(map.unproject([x - 4 * Math.max(width, height), y]));
  const r = Math.hypot(edge[0] - x, edge[1] - y);
  return Number.isFinite(r) && r > 20 && 2 * r < 0.96 * Math.max(width, height) && r < 0.62 * height ? { x, y, r } : null;
}

/** While it is thought and looked for: lights go round the planet itself. */
export default function Waiting({ found }: { found: boolean }) {
  const map = useMap();
  const ref = useRef<HTMLDivElement>(null);
  const sky = useRef<HTMLCanvasElement>(null);
  const swarm = useRef<Swarm | null>(null);
  const over = useRef(false);
  over.current = found;
  useEffect(() => {
    const el = ref.current;
    if (!map || !el) return;
    let frame = 0;
    let was = '';
    let size = 1;
    const canvas = sky.current!;
    const fit = () => {
      const k = Math.min(devicePixelRatio, 1.5);
      Object.assign(canvas, { width: Math.round(canvas.clientWidth * k), height: Math.round(canvas.clientHeight * k) });
    };
    fit();
    const sized = new ResizeObserver(fit);
    sized.observe(canvas);
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
      const [line, at] = [document.querySelector('.nano__line')?.getBoundingClientRect(), canvas.getBoundingClientRect()];
      swarm.current = swarmOn(canvas, line ? [line.right - at.left - 30, line.top - at.top + line.height / 2] : [at.width / 2, at.height], isPhone() ? 130 : 230);
    }
    const follow = (time: number) => {
      frame = requestAnimationFrame(follow);
      const { width, height } = mapArea();
      const disc = discOf(map, width, height);
      const { x, y, r } = disc ?? { x: (width + taken.left) / 2, y: (height - taken.bottom) / 2, r: Math.min(width, height) * 0.17 };
      swarm.current?.fall(over.current ? time : null);
      swarm.current?.draw(time, { x, y, r }, { fast: nano.get().phase === 'looking', planet: !!disc });
      const now = `${!!disc} ${x.toFixed(1)} ${y.toFixed(1)} ${r.toFixed(1)}`;
      if (now === was) return;
      was = now;
      el.toggleAttribute('data-planet', !!disc);
      el.style.setProperty('--x', `${x.toFixed(1)}px`);
      el.style.setProperty('--y', `${y.toFixed(1)}px`);
      // Drawn at one size and scaled: the lights are not painted anew while the planet comes and goes.
      if (Math.abs(r / size - 1) > 0.25) el.style.setProperty('--r', `${(size = Math.round(r))}px`);
      el.style.setProperty('--k', (r / size).toFixed(4));
    };
    frame = requestAnimationFrame(follow);
    return () => {
      cancelAnimationFrame(frame);
      sized.disconnect();
    };
  }, [map]);
  return (
    <div ref={ref} className="nano__wait" data-found={found || undefined} aria-hidden>
      <div className="wait__world">
        <span className="wait__rim" />
        <span className="wait__scan" />
        <span className="wait__ping" />
        <span className="wait__ping" />
        {(['one', 'two'] as const).map((n) => (
          <span key={n} className="wait__way" data-way={n}>
            <span data-half="back">
              <i />
            </span>
            <span data-half="front">
              <i />
            </span>
          </span>
        ))}
      </div>
      <canvas ref={sky} className="wait__sky" />
    </div>
  );
}

/** The same in words, in the panel: on the planet they would lie on the names of the countries. */
export function Working() {
  const lang = useLang();
  const d = nanoDict[lang];
  const { text, got, phase } = useNano((s) => s);
  const filming = useFilm((s) => s.step === 'preparing');
  return (
    <div className="nano__work">
      <p className="nano__said">
        <Rise text={text} />
      </p>
      <p className="work__state" role="status">
        <span className="work__pulse" aria-hidden>
          <i />
          <i />
          <i />
        </span>
        <span className="work__words">{filming ? filmDict[lang].preparing : phase === 'looking' ? d.looking : d.thinking}</span>
      </p>
      {got.length > 0 && (
        <ul className="wait__got">
          {got.map((name, i) => (
            <li key={name} style={{ '--i': i } as CSSProperties}>
              <MapPin size={15} aria-hidden />
              {name}
            </li>
          ))}
        </ul>
      )}
      <div className="work__lines" aria-hidden>
        <i />
        <i />
        <i />
      </div>
    </div>
  );
}
