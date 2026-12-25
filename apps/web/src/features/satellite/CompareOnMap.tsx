import { ChevronsLeftRight } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { satelliteDict } from '../../i18n/satellite';
import { useFormat } from '../../lib/format';
import { nav, refine, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore, mapState, useMap } from '../../map/controller';
import { PictureOnMap } from '../layers/PictureOnMap';
import { opacityOf, useCatalog, useOpacities } from '../layers/store';
import { useHalves } from './halves';
import type { Pair } from './days';
import { setPair, useCentre, usePair } from './store';
import './compare.css';

/** Two pictures and the divider between them. The right one is the picture that is on; only the left one is drawn here. */
export default function CompareOnMap() {
  const pair = usePair();
  const wanted = useNav((n) => n.compare !== null);
  const known = useCatalog((s) => !!s.catalog && !s.catalog.preparing);
  const halves = useNav((n) => n.halves);
  const key = pair && [pair.left.layer.id, pair.left.day.at, pair.right.layer.id, pair.right.day.at].join();
  useEffect(() => {
    // The address says what is really shown: this server may have other days than the link asked for.
    if (pair) setPair({ ...pair, at: nav.get().compare ?? pair.at });
    else if (wanted && known) refine({ compare: null, halves: null });
  }, [key, wanted, known, halves === null]);
  return pair ? <Compared pair={pair} /> : null;
}

const STEP: Readonly<Record<string, number>> = { ArrowLeft: -0.02, ArrowDown: -0.02, ArrowRight: 0.02, ArrowUp: 0.02, PageDown: -0.1, PageUp: 0.1, Home: -1, End: 1 };
const inside = (v: number) => Math.min(1, Math.max(0, v));

function Compared({ pair }: { pair: Pair }) {
  const map = useMap();
  const lang = useLang();
  const c = satelliteDict[lang].compare;
  const f = useFormat();
  const centre = useCentre();
  const zoom = useStore(cameraStore, (x) => Math.floor(x.zoom * 4) / 4);
  const loaded = useStore(mapState, (s) => s.loaded);
  const [left, right] = useHalves(pair, centre, zoom, lang);
  const opacity = opacityOf(pair.left.layer, useOpacities());
  // While it is moved the address waits: browsers count its changes.
  const [live, setLive] = useState<number | null>(null);
  const at = live ?? pair.at;
  const box = useRef<HTMLDivElement>(null);
  const held = useRef(0);

  useEffect(() => map?.setCompare(at), [map, at]);
  useEffect(() => () => map?.setCompare(null), [map]);
  useEffect(() => {
    if (live === null) return;
    const timer = setTimeout(() => {
      refine({ compare: live });
      setLive(null);
    }, 200);
    return () => clearTimeout(timer);
  }, [live]);

  const to = (x: number) => {
    const r = box.current!.getBoundingClientRect();
    setLive(inside((x - held.current - r.left) / r.width));
  };
  const down = (e: PointerEvent<HTMLElement>) => {
    if (e.button) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const r = box.current!.getBoundingClientRect();
    // It is held where it was taken and does not jump under the pointer.
    held.current = e.clientX - (r.left + at * r.width);
  };
  const move = (e: PointerEvent<HTMLElement>) => e.currentTarget.hasPointerCapture(e.pointerId) && to(e.clientX);
  const keys = (e: KeyboardEvent) => {
    const step = STEP[e.key];
    if (!step || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    setLive(inside(Math.round((at + step) * 1000) / 1000));
  };
  const percent = `${f.number(Math.round(at * 100))}\u00A0%`;
  return (
    <>
      <PictureOnMap layer={pair.left.layer} of={pair.left.day.version} id="compare/left" opacity={opacity} side="left" />
      {loaded && (
        <div ref={box} className="compare" style={{ '--at': `${at * 100}%` } as CSSProperties}>
          <span className="compare__line" onPointerDown={down} onPointerMove={move} aria-hidden />
          <span className="compare__tag compare__tag--left" aria-hidden>
            {left.text}
          </span>
          <span className="compare__tag compare__tag--right" aria-hidden>
            {right.text}
          </span>
          <button
            type="button"
            className="compare__grip"
            role="slider"
            aria-label={c.divider}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(at * 100)}
            aria-valuetext={c.position(left.text, right.text, percent)}
            onPointerDown={down}
            onPointerMove={move}
            onKeyDown={keys}
          >
            <ChevronsLeftRight size={20} aria-hidden />
          </button>
        </div>
      )}
    </>
  );
}
