import type { LngLat } from '@jafari/maps';
import { Button, Note, Segmented, Skeleton, toast } from '@jafari/maps-ui';
import { CircleDot, Crosshair, Layers, Pentagon, Ruler, Trash2, Undo2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { go } from '../../lib/nav';
import { freeCentre, useMapClick } from '../../map/controller';
import { addLayer } from '../places/layers';
import { Elevation } from '../route/Elevation';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { type Measured, measure, say } from './api';
import { useBody, useWords } from './body';
import { circle, curved, distance } from './geo';
import { More } from './More';
import { addPoint, crosses, type Kind, LEAST, ruler, setKind, useRuler } from './ruler';
import { useAmount } from './words';
import '../measure/measure.css';

const ICONS = { line: Ruler, area: Pentagon, crater: CircleDot } as const;
type Shown = Exclude<Kind, 'profile'>;
/** A corner being dragged or a row of quick clicks is asked about once. */
const PAUSE = 250;

export default function MeasureSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const c = useWords();
  const f = useFormat();
  const { radius, dataset } = useBody();
  const { kind: asked, points } = useRuler();
  // Heights stand under every line: asked for alone, they are the same.
  const kind: Shown = asked === 'profile' ? 'line' : asked;
  const [busy, setBusy] = useState(false);
  useMapClick((e) => {
    addPoint(e.lngLat);
    return true;
  });
  const crossing = useMemo(() => kind === 'area' && crosses(points), [kind, points]);
  const ready = points.length >= LEAST[kind] && !crossing;
  const save = async () => {
    setBusy(true);
    try {
      // With the turns of the shortest arcs in it: another program would join the corners by straight lines.
      const ring = kind === 'crater' ? circle(points[0]!, distance(points[0]!, points[1]!, radius), radius) : kind === 'area' ? curved([...points, points[0]!]) : null;
      const geometry = ring ? { type: 'Polygon' as const, coordinates: [ring] } : { type: 'LineString' as const, coordinates: curved(points) };
      await addLayer(t.measure.layerName(f.date(Date.now())), { type: 'FeatureCollection', features: [{ type: 'Feature', properties: {}, geometry }] });
      ruler.set({ points: [] });
      go({ panel: 'places' });
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Sheet id="measure" title={t.measure.title} onClose={onClose} snap="half">
      <div className="section">
        <h3>{t.measure.kind}</h3>
        <Segmented<Shown> label={t.measure.kind} value={kind} onChange={setKind} options={(['line', 'area', 'crater'] as const).map((value) => ({ value, label: c.measure.kinds[value], icon: ICONS[value] }))} />
      </div>
      <div className="section">
        {crossing ? <Note tone="warning">{t.measure.crossing}</Note> : ready ? <Answer key={kind} kind={kind} points={points as LngLat[]} /> : <p className="muted">{c.measure.start[kind][Math.min(points.length, c.measure.start[kind].length - 1)]}</p>}
        <div className="tiles">
          <Button icon={Crosshair} onClick={() => addPoint(freeCentre())}>
            {t.measure.atCenter}
          </Button>
          <Button icon={Layers} loading={busy} disabled={!ready} onClick={save}>
            {t.measure.saveLayer}
          </Button>
          <Button icon={Undo2} disabled={!points.length} onClick={() => ruler.set({ points: points.slice(0, -1) })}>
            {t.measure.undo}
          </Button>
          <Button icon={Trash2} disabled={!points.length} onClick={() => ruler.set({ points: [] })}>
            {t.measure.clear}
          </Button>
        </div>
      </div>
      {ready && kind === 'line' && dataset.terrain && <Profile points={points as LngLat[]} />}
      {kind !== 'crater' && points.length > 2 && <Segments points={points} closed={kind === 'area'} />}
      <div className="section">
        <Note>{c.measure.sphere}</Note>
      </div>
    </Sheet>
  );
}

function useAnswer<K extends Kind>(kind: K, points: LngLat[]) {
  const { id, dataset } = useBody();
  return useLoad<Measured[K]>(`${dataset.version} ${kind} ${JSON.stringify(points)}`, (s) => measure(id, kind, points, s), { delay: PAUSE, keep: true });
}

function Answer({ kind, points }: { kind: Shown; points: LngLat[] }) {
  const { data, error, reload, waiting, loading } = useAnswer(kind, points);
  if (error) return <Failure error={error} retry={reload} waiting={waiting} />;
  if (!data) return <Skeleton height={52} />;
  return (
    <div className="stack" aria-live="polite" aria-busy={loading || undefined}>
      {kind === 'line' && <Length of={data as Measured['line']} />}
      {kind === 'area' && <Area of={data as Measured['area']} />}
      {kind === 'crater' && <Crater of={data as Measured['crater']} points={points} />}
    </div>
  );
}

const Figure = ({ value, sub }: { value: string; sub?: string }) => (
  <div className="figure">
    <strong className="jm-num">{value}</strong>
    {sub && <span className="muted jm-num">{sub}</span>}
  </div>
);
function Length({ of }: { of: Measured['line'] }) {
  return <Figure value={useFormat().length(of.length_m)} />;
}
function Area({ of }: { of: Measured['area'] }) {
  const t = useT();
  const f = useFormat();
  return <Figure value={f.area(of.area_m2)} sub={of.perimeter_m ? `${t.measure.perimeter} ${f.length(of.perimeter_m)}` : undefined} />;
}

/** Heights along the line, as under a line of the Earth. */
function Profile({ points }: { points: LngLat[] }) {
  const t = useT();
  const c = useWords();
  const { id } = useBody();
  const { data, error, reload, waiting } = useAnswer('profile', points);
  const geometry = useMemo(() => curved(points), [points]);
  if (data?.profile.height.some((h) => h !== null))
    return (
      <div className="line-profile">
        <Elevation sea={false} profile={data.profile} geometry={geometry} notes={<p className="muted small">{c.bodies[id]?.heights ?? c.heights}</p>} />
      </div>
    );
  return (
    <div className="section">
      <h3>{t.route.elevation}</h3>
      {error ? <Failure error={error} retry={reload} waiting={waiting} /> : data ? <Note>{c.measure.noHeights}</Note> : <Skeleton height={232} />}
    </div>
  );
}

function Crater({ of, points }: { of: Measured['crater']; points: LngLat[] }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const { id, radius } = useBody();
  const m = (v: number | null | undefined) => (v === null || v === undefined ? c.noData : amount(v, 'm', 0));
  const method = typeof of.method === 'string' ? of.method : say(of.method, lang);
  return (
    <>
      <Figure value={m(of.depth_m)} sub={of.uncertainty_m ? `${c.measure.depth}, ±\u00A0${m(of.uncertainty_m)}` : c.measure.depth} />
      <dl className="facts facts--flush">
        {(
          [
            [c.measure.rim, m(of.rim_m)],
            [c.measure.floor, m(of.floor_m)],
            [c.measure.diameter, amount(of.diameter_m ?? 2 * distance(points[0]!, points[1]!, radius), 'm')],
          ] as const
        ).map(([label, v]) => (
          <div key={label} className="fact">
            <dt>{label}</dt>
            <dd className="jm-num">{v}</dd>
          </div>
        ))}
      </dl>
      <More>
        <p className="muted small">
          {c.bodies[id]?.heights ?? c.heights} {method}
        </p>
      </More>
    </>
  );
}

function Segments({ points, closed }: { points: readonly LngLat[]; closed: boolean }) {
  const t = useT();
  const f = useFormat();
  const { radius } = useBody();
  const all = closed ? [...points, points[0]!] : points;
  return (
    <div className="section">
      <h3>{t.measure.segments}</h3>
      <ol className="segments jm-num">
        {all.slice(1).map((p, i) => (
          <li key={i}>
            <span className="muted">{t.measure.segment(i + 1, closed && i === points.length - 1 ? 1 : i + 2)}</span>
            <span>{f.length(distance(all[i]!, p, radius))}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}
