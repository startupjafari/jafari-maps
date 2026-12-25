import type { FlowOverlay, LngLat } from '@jafari/maps';
import { useMemo } from 'react';
import { useLang } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { load, save } from '../../lib/storage';
import { createStore, useStore } from '../../lib/store';
import { useMapColors, useOverlay } from '../../map/controller';
import { ToggleTile } from '../ToggleTile';

const direction = createStore<{ on: boolean }>({ on: load('direction', (v): v is boolean => typeof v === 'boolean', false) });
direction.subscribe(() => save('direction', direction.get().on));

/** Which way a route or a recorded track goes: lights of the colour of its edge along the line, which stays as it is. It is off until it is asked for. */
export function Direction({ id, lines, order }: { id: string; lines: LngLat[][]; order: number }) {
  const c = analyticsDict[useLang()];
  const on = useStore(direction, (s) => s.on);
  const { casing } = useMapColors();
  useOverlay(
    id,
    useMemo((): FlowOverlay | null => (on && lines.length ? { type: 'flows', coordinates: lines, color: casing, widths: lines.map(() => 3), order } : null), [on, lines, casing, order]),
  );
  return (
    <div className="stack stack--tight">
      <ToggleTile label={c.way} hint={c.wayHint} checked={on} onChange={(on) => direction.set({ on })} />
      {on && <p className="muted small">{c.wayAbout}</p>}
    </div>
  );
}
