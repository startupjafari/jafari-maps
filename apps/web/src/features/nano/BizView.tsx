import type { Overlay } from '@jafari/maps';
import { Button } from '@jafari/maps-ui';
import { Car, Circle } from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { bizDict } from '../../i18n/nano-biz';
import { type PinSpec, useMapColors, useOverlay, usePins } from '../../map/controller';
import { changeBiz, leaveBiz } from './biz-run';
import { useBiz } from './biz-store';
import { Field } from './LandView';
import './land.css';

/** Zones, territories and the branches in them, with what can be changed. On the map as long as the answer is. */
export default function BizView() {
  const { ask, lang, branches, km, minutes, roads, into, painted, counting } = useBiz((s) => s);
  const w = bizDict[lang];
  const colors = useMapColors();
  useEffect(() => leaveBiz, []);
  const areas = useMemo((): Overlay | null => (painted.areas.length ? { type: 'fill', coordinates: painted.areas.map((a) => a.rings), color: painted.areas[0]!.color, colors: painted.areas.map((a) => a.color), opacity: 0.22, order: 12, outline: { color: colors.casing, width: 1.5 } } : null), [painted, colors]);
  const cells = useMemo((): Overlay | null => (painted.cells?.ids.length ? { type: 'hexes', cells: painted.cells.ids, colors: painted.cells.colors, color: '#e03131', opacity: 0.6, order: 13 } : null), [painted]);
  const points = useMemo((): Overlay | null => (branches?.list.length ? { type: 'points', coordinates: branches.list.map((b) => b.at), color: '#1c7ed6', width: branches.list.length > 200 ? 8 : 12, order: 32, outline: { color: '#ffffff', width: 2 } } : null), [branches]);
  const rivals = useMemo((): Overlay | null => (painted.rivals.length ? { type: 'points', coordinates: painted.rivals, color: '#e03131', width: 12, order: 31, outline: { color: '#ffffff', width: 2 } } : null), [painted]);
  useOverlay('nano-biz-areas', areas);
  useOverlay('nano-biz-cells', cells);
  useOverlay('nano-biz-points', points);
  useOverlay('nano-biz-rivals', rivals);
  usePins(useMemo((): PinSpec[] => painted.spots.map((at, i): PinSpec => ({ key: `biz-${i}`, position: at, label: String(i + 1), kind: 'pin', text: String(i + 1) })).reverse(), [painted]));
  if (!ask || ask.do === 'compare' || ask.do === 'rivals' || ask.do === 'sales' || (!branches && ask.do !== 'split')) return painted.legend.length ? <Legend /> : null;

  const zoned = ask.do !== 'split' && ask.do !== 'depot';
  return (
    <div className="land" aria-busy={counting}>
      <Legend />
      <div className="land__fields">
        {zoned && !roads && <Field label={w.ask.km} value={km} min={0.2} max={30} onChange={(v) => changeBiz({ km: v! })} />}
        {zoned && roads && <Field label={w.ask.minutes} value={minutes} min={1} max={60} step={1} onChange={(v) => changeBiz({ minutes: Math.round(v!) })} />}
        {ask.do === 'split' && <Field label={w.ask.into} value={into} min={2} max={20} step={1} onChange={(v) => changeBiz({ into: Math.round(v!) })} />}
      </div>
      {ask.do !== 'split' && (
        <div className="land__do">
          <Button variant="secondary" icon={roads ? Circle : Car} onClick={() => changeBiz({ roads: !roads }, 0)}>{roads ? w.byCircle : w.byRoads}</Button>
        </div>
      )}
      {ask.do !== 'split' && !roads && branches?.from === 'file' && <p className="land__state">{w.consent}</p>}
      <p className="land__state" role="status">{counting ? w.counting : ''}</p>
    </div>
  );
}

function Legend() {
  const legend = useBiz((s) => s.painted.legend);
  return legend.length ? <ul className="land__legend">{legend.map((l) => <li key={l.text}><span style={{ background: l.color }} aria-hidden />{l.text}</li>)}</ul> : null;
}
