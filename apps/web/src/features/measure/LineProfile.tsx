import type { LngLat } from '@jafari/maps';
import { Note, Skeleton } from '@jafari/maps-ui';
import { useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { profileDict } from '../../i18n/profile';
import { ApiError, getElevations } from '../../lib/api';
import { useDataset, useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { densify } from '../../lib/geo';
import { Elevation } from '../route/Elevation';
import { Failure } from '../search/SearchSheet';
import { isFine, lineHeights, PER_REQUEST, samples } from './heights';
import './measure.css';

/** A corner being dragged or a row of quick clicks is asked about once. */
const PAUSE = 300;

async function heightsAt(points: LngLat[], dataset: string, signal: AbortSignal) {
  const parts: LngLat[][] = [];
  for (let i = 0; i < points.length; i += PER_REQUEST) parts.push(points.slice(i, i + PER_REQUEST));
  return (await Promise.all(parts.map((p) => getElevations(p, dataset, signal)))).flat();
}

/** Heights along the measured line, or why there are none. */
export function LineProfile({ points, length }: { points: LngLat[]; length: number }) {
  const t = useT();
  const c = profileDict[useLang()];
  const f = useFormat();
  const d = useDataset();
  // The line as it is drawn.
  const geometry = useMemo(() => densify(points), [points]);
  const { step, points: at } = useMemo(() => samples(geometry, length), [geometry, length]);
  const { data, error, reload, waiting } = useLoad(d?.terrain ? `${d.id} ${d.version} ${JSON.stringify(points)}` : null, (s) => heightsAt(at, d!.id, s), { delay: PAUSE });
  const found = useMemo(() => data && lineHeights(data, step), [data, step]);
  if (!d) return null;

  const missing = !d.terrain || (error instanceof ApiError && error.code === 'no_terrain_data');
  if (!missing && found) {
    const { profile, steepest } = found;
    return (
      <div className="line-profile">
        <Elevation
          profile={profile}
          geometry={geometry}
          more={[[c.steepest, steepest ? `${f.number(steepest.slope * 100, steepest.slope < 0.0995 ? 1 : 0)}${c.percent}` : '—']]}
          notes={
            <p className="muted small">
              {steepest ? c.over(f.distance(steepest.over)) : c.short} {!isFine(step) && c.sparse(f.distance(step))} {t.object.elevationHint}.
            </p>
          }
        />
      </div>
    );
  }
  return (
    <div className="section">
      <h3>{t.route.elevation}</h3>
      {missing ? (
        <Note>{c.noTerrain}</Note>
      ) : error ? (
        <Failure error={error} retry={reload} waiting={waiting} />
      ) : data ? (
        <Note>{c.unknown}</Note>
      ) : (
        <div role="status">
          <span className="jm-sr">{c.loading}</span>
          <Skeleton height={232} />
        </div>
      )}
    </div>
  );
}
