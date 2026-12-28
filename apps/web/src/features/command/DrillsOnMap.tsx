import type { Overlay } from '@jafari/maps';
import { Siren } from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { useLang } from '../../i18n';
import { riskDict } from '../../i18n/nano-risk';
import { openCentre } from '../../lib/nav';
import { useOverlay, usePins } from '../../map/controller';
import { ring } from '../nano/risk-geo';
import { drills, loadDrills, useDrills } from './duty';
import { openTab } from './store';
import './drills.css';

const EVERY = 60_000;
/** Grey and violet, not the colours of real events: nobody may take a drill for one. */
const COLOR = '#7c5cc4';

/** Drills are seen by everybody who is signed in, whatever is open: a made-up event with its mark on the map and over it. */
export default function DrillsOnMap() {
  const lang = useLang();
  const w = riskDict[lang].drill;
  const list = useDrills();
  useEffect(() => {
    const ctl = new AbortController();
    const look = () => !document.hidden && void loadDrills(ctl.signal).catch(() => {});
    look();
    const id = setInterval(look, EVERY);
    return () => (ctl.abort(), clearInterval(id), drills.set({ list: [] }));
  }, []);
  useOverlay('command/drills', useMemo((): Overlay | null => (list.length ? { type: 'fill', coordinates: list.map((d) => [ring(d.position, d.km)]), color: COLOR, opacity: 0.16, outline: { color: COLOR, width: 3 }, order: 15 } : null), [list]));
  usePins(useMemo(() => list.map((d) => ({ key: d.id, position: d.position, kind: 'pin' as const, icon: Siren, color: COLOR, label: `${w.mark}. ${d.name}`, onClick: () => (openCentre(), openTab('journal')) })), [list, w]));
  if (!list.length) return null;
  return (
    <button type="button" className="drill-banner" role="status" onClick={() => (openCentre(), openTab('journal'))}>
      <Siren size={18} aria-hidden />
      <span>
        <strong>{w.mark}</strong> {list.map((d) => d.name).join('; ')}
      </span>
    </button>
  );
}
