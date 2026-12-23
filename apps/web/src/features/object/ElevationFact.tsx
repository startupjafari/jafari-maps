import type { LngLat } from '@jafari/maps';
import { Skeleton } from '@jafari/maps-ui';
import { useT } from '../../i18n';
import { useElevation } from '../../lib/data';
import { useFormat } from '../../lib/format';

/** Height of the point by the terrain model, with what the model really measures. Nothing where it is unknown. */
export function ElevationFact({ point }: { point: LngLat }) {
  const t = useT();
  const f = useFormat();
  const { height, loading } = useElevation(point);
  if (!loading && height === null) return null;
  return (
    <div className="fact">
      <dt>{t.object.elevation}</dt>
      <dd>
        {height === null ? <Skeleton width="50%" /> : `≈\u00A0${f.number(height)}\u00A0${t.units.m}`}
        <span className="cap muted small">{t.object.elevationHint}</span>
      </dd>
    </div>
  );
}
