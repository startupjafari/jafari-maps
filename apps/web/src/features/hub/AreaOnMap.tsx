import { Button, toast } from '@jafari/maps-ui';
import { useEffect, useRef } from 'react';
import { useLang, useT } from '../../i18n';
import { hubDict } from '../../i18n/hub';
import { seen } from '../../lib/geo';
import { go } from '../../lib/nav';
import { mapArea, mapState } from '../../map/controller';
import { hubUi, setFilter, useHubUi } from './store';
import './area.css';

/** The box of the Earth under an element. On a turned map or a globe its corners say less than the whole edge. */
function boundsUnder(e: Element) {
  const { map } = mapState.get();
  if (!map) return null;
  const [r, a] = [e.getBoundingClientRect(), mapArea()];
  const steps = [0, 0.25, 0.5, 0.75, 1];
  const edge = steps.flatMap((k): [number, number][] => [[k, 0], [k, 1], [0, k], [1, k]]);
  const points = edge.map(([x, y]) => map.unproject([r.left - a.left + x * r.width, r.top - a.top + y * r.height]));
  return points.every((p) => p.every(Number.isFinite)) ? seen(points, map.camera().center) : null;
}

export default function AreaOnMap() {
  return useHubUi((s) => s.drawing) ? <Frame /> : null;
}

function Frame() {
  const t = useT();
  const c = hubDict[useLang()];
  const frame = useRef<HTMLDivElement>(null);
  const done = useRef<HTMLDivElement>(null);
  const leave = () => {
    hubUi.set({ drawing: false });
    go({ admin: 'hub' });
  };
  useEffect(() => {
    done.current?.querySelector<HTMLElement>('.jm-btn--primary')?.focus();
    const keys = (e: KeyboardEvent) => e.key === 'Escape' && leave();
    addEventListener('keydown', keys);
    return () => {
      removeEventListener('keydown', keys);
      hubUi.set({ drawing: false });
    };
  }, []);
  return (
    <div className="hub-area">
      <div ref={frame} className="hub-area__frame" aria-hidden />
      <section ref={done} className="hub-area__bar" aria-label={c.frameTitle}>
        <b>{c.frameTitle}</b>
        <p className="small">{c.frameText}</p>
        <div className="actions">
          <Button onClick={leave}>{t.app.cancel}</Button>
          <Button
            variant="primary"
            onClick={() => {
              const bbox = frame.current && boundsUnder(frame.current);
              if (!bbox) return toast(c.frameFailed, { tone: 'error' });
              setFilter({ bbox });
              leave();
            }}
          >
            {c.frameDone}
          </Button>
        </div>
      </section>
    </div>
  );
}
