import { Segmented, Skeleton, Switch } from '@jafari/maps-ui';
import { Globe, Maximize } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { num } from '../../i18n/plural';
import { useLoad } from '../../lib/data';
import { useNav } from '../../lib/nav';
import { createStore, useStore } from '../../lib/store';
import { cameraStore, freeArea, freeCentre, mapState } from '../../map/controller';
import { Choice } from '../Choice';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { type BodyLayer, getValues, say } from './api';
import { useBody, useWords } from './body';
import { groupIcon } from './groups';
import { isMisread } from './LayerDetails';
import { SourceFact } from './Source';
import { cap, MOST, numbersOf, onScreen, sharesOf } from './spread';
import { MOST_LAYERS, putAway, putOn } from './store';
import { useReading } from './words';

/** Outlives the sheet: opened again, it answers the same question. */
const asked = createStore<{ layer: string | null }>({ layer: null });

/** Numbers of one layer over what the map shows: there are no people and no shops to count, but there is the ground. */
export default function AnalyticsSheet({ onClose }: { onClose(): void }) {
  const lang = useLang();
  const c = useWords();
  const { layers } = useBody();
  const items = layers.filter((l) => l.values && !l.base);
  const id = useStore(asked, (s) => s.layer);
  const layer = items.find((l) => l.id === id);
  const [whole, setWhole] = useState(false);
  return (
    <Sheet id="analytics" title={analyticsDict[lang].title} onClose={onClose}>
      <div className="section">
        <h3>{c.analytics.what}</h3>
        {!layer && <p className="muted small">{c.analytics.choose}</p>}
        <Choice label={c.analytics.what} value={layer?.id ?? null} onChange={(x) => asked.set({ layer: x })} items={items.map((l) => ({ id: l.id, label: say(l.names, lang, l.id), icon: groupIcon(l.group) }))} />
      </div>
      {layer && (
        <>
          <Answer key={layer.id} layer={layer} whole={whole} />
          <div className="section">
            <h3>{c.analytics.where}</h3>
            <Segmented
              label={c.analytics.where}
              value={whole ? 'whole' : 'seen'}
              onChange={(v) => setWhole(v === 'whole')}
              options={[
                { value: 'seen', label: c.analytics.seen, icon: Maximize },
                { value: 'whole', label: c.analytics.whole, icon: Globe },
              ]}
            />
          </div>
        </>
      )}
    </Sheet>
  );
}

function Answer({ layer: l, whole }: { layer: BodyLayer; whole: boolean }) {
  const lang = useLang();
  const c = useWords();
  const reading = useReading();
  const { id: body, dataset, layers } = useBody();
  const on = useNav((n) => n.bodyLayers);
  const full = layers.filter((x) => !x.base && x.id in on).length >= MOST_LAYERS;
  const view = useStore(cameraStore, ({ center: [lon, lat], zoom, bearing, pitch }) => `${lon.toFixed(3)} ${lat.toFixed(3)} ${zoom.toFixed(2)} ${bearing.toFixed()} ${pitch.toFixed()}`);
  const { data, error, loading, reload, waiting } = useLoad(
    `${dataset.version} ${l.id} ${whole ? 'whole' : view}`,
    async (signal) => {
      const { map } = mapState.get();
      const points = whole || !map ? cap([0, 0], Math.PI, MOST) : onScreen(map, freeCentre(), freeArea());
      const values = points.length ? (await getValues(body, points, [l.id], signal))[l.id] : [];
      return { values: (values ?? []).filter((v) => v !== null) };
    },
    // While the map moves nothing is asked.
    { delay: 500, keep: true },
  );
  const share = (v: number) => num(lang, v * 100, v < 0.1 ? 1 : 0);
  const classes = l.legend?.kind === 'classes' ? l.legend.items : null;
  const n = data && !classes ? numbersOf(data.values) : null;
  return (
    <section className="section" aria-label={say(l.names, lang, l.id)} aria-busy={loading || undefined}>
      <h3>{say(l.names, lang, l.id)}</h3>
      {error ? (
        <Failure error={error} retry={reload} waiting={waiting} />
      ) : !data ? (
        <Skeleton height={220} />
      ) : !data.values.length ? (
        <p className="muted">{c.analytics.nothing}</p>
      ) : (
        <>
          {n && (
            <>
              <dl className="kinds">
                {([['mean', n.mean], ['least', n.least], ['most', n.most]] as const).map(([k, v]) => (
                  <div key={k}>
                    <dt>{c.analytics[k]}</dt>
                    <dd className="jm-num">{reading(l, v)}</dd>
                  </div>
                ))}
              </dl>
              <h4>{c.analytics.spread}</h4>
              <div>
                <ul className="spread">
                  {n.bins.map((b, i) => {
                    const step = (n.most - n.least) / n.bins.length;
                    const told = c.analytics.bin(reading(l, n.least + i * step), reading(l, n.least + (i + 1) * step), share(b));
                    return <li key={i} style={{ height: `${(b / Math.max(...n.bins)) * 100}%` }} aria-label={told} data-tip={told} />;
                  })}
                </ul>
                <p className="spread__ends jm-num" aria-hidden>
                  <span>{reading(l, n.least)}</span>
                  <span>{reading(l, n.most)}</span>
                </p>
              </div>
            </>
          )}
          {classes && (
            <>
              <h4>{c.analytics.shares}</h4>
              <ul className="shares">
                {sharesOf(data.values).map(([k, v]) => (
                  <li key={k}>
                    <i style={{ background: classes.find((x) => Number(x.code) === k)?.color }} aria-hidden />
                    <span>{reading(l, k)}</span>
                    <span className="jm-num">{share(v)}{'\u00A0'}%</span>
                  </li>
                ))}
              </ul>
            </>
          )}
          <p className="muted small">
            {c.analytics.points(num(lang, data.values.length))} {isMisread(l) && say(l.caveat, lang)} {c.source}: <SourceFact source={l.source} />
          </p>
        </>
      )}
      <Switch label={c.weather.onMap(say(l.names, lang, l.id))} checked={l.id in on} disabled={full && !(l.id in on)} onChange={(yes) => (yes ? putOn(l) : putAway(l.id))} />
    </section>
  );
}
