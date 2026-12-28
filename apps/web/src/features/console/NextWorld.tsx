import type { NeighbourSpot } from '@jafari/maps';
import { IconButton } from '@jafari/maps-ui';
import { X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { bodiesDict } from '../../i18n/bodies';
import { bodyOf, datasets } from '../../lib/data';
import { toBody, useNav } from '../../lib/nav';
import { load, save } from '../../lib/storage';
import { useStore } from '../../lib/store';
import { mapState, onWorldPressed } from '../../map/controller';
import { ballPadding } from './ball';

/** Bodies the engine draws in the sky of the Earth. */
const DRAWN = ['moon'] as const;
const SEEN = 'worlds-hint';
/** How long the hint stays by itself, ms. */
const HINT = 14_000;

/** The other world in the sky: its name, a button in its place for the keyboard, and once a word about what a press does. */
export function NextWorld() {
  const c = bodiesDict[useLang()];
  const { map, world, going, loaded } = useStore(mapState, (s) => s);
  const other = useStore(datasets, (s) => (world === null ? DRAWN.find((b) => s.bodies.some((d) => bodyOf(d) === b)) : s.current ? 'earth' : undefined)) ?? null;
  const time = useNav((n) => (n.body ? n.time : null));
  const box = useRef<HTMLDivElement>(null);
  // Only what changes the words is of React; the place follows every frame of the map.
  const [look, setLook] = useState<'none' | 'drawn' | 'real'>('none');
  const [over, setOver] = useState(false);
  const [hint, setHint] = useState(() => !load(SEEN, (v): v is true => v === true, false as true));

  useEffect(() => {
    if (!map || !other) return;
    const put = () => map.setNeighbour({ id: other, padding: ballPadding(), ...(time === null ? {} : { time }) });
    put();
    addEventListener('resize', put);
    return () => {
      removeEventListener('resize', put);
      map.setNeighbour(null);
    };
  }, [map, other, time]);
  useEffect(() => {
    if (!map || !other) return;
    const place = (s: NeighbourSpot | null) => {
      const el = box.current;
      if (s && el) {
        el.style.setProperty('--x', `${s.x}px`);
        el.style.setProperty('--y', `${s.y}px`);
        el.style.setProperty('--r', `${s.radius}px`);
        el.toggleAttribute('data-left', s.x > innerWidth / 2);
        el.toggleAttribute('data-up', s.y > innerHeight / 2);
      }
      setLook(s ? (s.toScale ? 'real' : 'drawn') : 'none');
    };
    place(map.neighbour());
    const off = [map.on('neighbour', place), map.on('bodyhover', (id) => setOver(id !== null))];
    return () => {
      off.forEach((f) => f());
      setLook('none');
      setOver(false);
    };
  }, [map, other]);
  const fly = () => other && toBody(other === 'earth' ? null : other);
  const latest = useRef(fly);
  latest.current = fly;
  useEffect(() => {
    onWorldPressed(() => latest.current());
    return () => onWorldPressed(null);
  }, []);
  const seen = () => {
    setHint(false);
    save(SEEN, true);
  };
  const shown = look !== 'none' && loaded && !going;
  useEffect(() => {
    if (!hint) return;
    // Whoever has flown knows.
    if (going) return seen();
    if (!shown) return;
    const timer = setTimeout(seen, HINT);
    return () => clearTimeout(timer);
  }, [hint, going, shown]);
  const target = useNav((n) => n.body) ?? 'earth';
  if (!other) return null;
  const truth = look === 'real' ? c.real : c.drawn;
  return (
    <>
      <div ref={box} className="next" hidden={!shown} data-over={over || undefined}>
        <button type="button" id="next-world" className="next__ball" aria-label={c.go[other]} aria-describedby="next-truth" onClick={fly} />
        <span className="next__name" aria-hidden>
          {c.names[other]}
        </span>
        {hint ? (
          <div className="next__hint">
            <p id="next-truth">
              <b>{c.hint[other]}</b> {truth}
            </p>
            <IconButton label={c.close} icon={X} onClick={seen} />
          </div>
        ) : (
          <div className="next__tip" id="next-truth">
            <b>{c.go[other]}</b> {truth}
          </div>
        )}
      </div>
      <div role="status" className="jm-sr">
        {going && c.onWay[target]}
      </div>
    </>
  );
}
