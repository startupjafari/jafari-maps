import { Button, Note, Select } from '@jafari/maps-ui';
import { FolderOpen, Scan } from 'lucide-react';
import { useMemo } from 'react';
import { useLang, useT } from '../../i18n';
import { analyticsDict } from '../../i18n/analytics';
import { num } from '../../i18n/plural';
import { boundsOf } from '../../lib/geo';
import { go } from '../../lib/nav';
import { useTheme } from '../../lib/settings';
import { framing, mapState } from '../../map/controller';
import { explain } from '../../lib/errors';
import { useLayers } from '../places/layers';
import { fitting, FLOW, type Flow, flowChoice, flowsOf, linesOf, numbersOf, useFlowChoice, WIDEST, widthOf } from './flows';
import { useFlowLayer } from './useFlowLayer';
import { bound } from './words';

const NONE = '-';
const show = (flows: readonly Flow[]) => {
  const box = boundsOf(flows.flatMap((f) => f.line));
  if (box) mapState.get().map?.fitBounds(box, { padding: framing(48), maxZoom: 15 });
};

/** Lines of a layer of the organization with a number: nothing is made up, so without such a layer there is only an explanation. */
export function FlowSection() {
  const t = useT();
  const lang = useLang();
  const c = analyticsDict[lang];
  const items = useLayers((s) => s.items);
  const { layer, key } = useFlowChoice();
  const { data, loading, error, gone } = useFlowLayer();
  const numbers = useMemo(() => (data ? numbersOf(data) : []), [data]);
  const found = useMemo(() => (data && key ? flowsOf(data, key) : null), [data, key]);
  const known = items?.some((l) => l.id === layer);
  return (
    <section className="section" aria-labelledby="flows">
      <h3 id="flows">{c.flows}</h3>
      {!items?.length ? (
        <>
          <p className="muted small">{c.flowsNone}</p>
          <Button icon={FolderOpen} block onClick={() => go({ panel: 'places' })}>
            {c.toPlaces}
          </Button>
        </>
      ) : (
        <>
          <p className="muted small">{c.flowsAbout}</p>
          <Select label={c.layer} value={known ? layer! : NONE} options={[{ value: NONE, label: c.noFlow }, ...items.map((l) => ({ value: l.id, label: l.name }))]} onChange={(id) => flowChoice.set({ layer: id === NONE ? null : id, key: null })} />
          {gone && <p className="muted small">{c.gone}</p>}
          {loading && <p className="muted small" role="status">{t.app.loading}</p>}
          {!!error && <Note tone="warning">{explain(error).title}</Note>}
          {data && !numbers.length && <Note>{linesOf(data) ? c.noNumbers : c.noLines}</Note>}
          {numbers.length > 0 && key && <Select label={c.property} value={key} options={numbers.map((n) => ({ value: n.key, label: n.key }))} onChange={(k) => flowChoice.set({ key: k })} />}
          {found && key && <Details key={`${layer} ${key}`} name={key} {...found} />}
        </>
      )}
    </section>
  );
}

function Details({ name, flows, without }: { name: string; flows: Flow[]; without: number }) {
  const lang = useLang();
  const c = analyticsDict[lang];
  const color = FLOW[useTheme()];
  const drawn = useMemo(() => fitting(flows), [flows]);
  const max = flows[0]?.value ?? 0;
  const least = drawn.at(-1)?.value ?? 0;
  // The largest, a half and a tenth of it: how thick they are here is how thick they are on the map.
  const steps = [1, 0.5, 0.1].map((k) => max * k).filter((v, i) => i === 0 || v >= least);
  const thin = (max * widthOf(0, 1)) / WIDEST;
  return (
    <>
      {max > 0 && (
        <>
          <ul className="flow-key" aria-label={name}>
            {steps.map((v) => (
              <li key={v}>
                <i style={{ height: widthOf(v, max), background: color }} aria-hidden />
                <span className="jm-num">{bound(lang, v)}</span>
              </li>
            ))}
          </ul>
          <p className="muted small">
            {c.unit(name)} {c.direction} {least < thin && c.thin(bound(lang, thin))}
          </p>
        </>
      )}
      {without > 0 && <p className="muted small">{c.without(without)}</p>}
      {drawn.length < flows.length && <Note tone="warning">{c.cut(flows.length - drawn.length)}</Note>}
      {max > 0 && (
        <>
          <h4 className="small">{c.largest}</h4>
          <ol className="list--bleed">
            {flows.slice(0, 5).map((f) => (
              <li key={f.index}>
                <button type="button" className="row" onClick={() => show([f])}>
                  <span className="row__text">
                    <span className="row__title">{f.name || c.nameless(f.index + 1)}</span>
                  </span>
                  <span className="jm-num">{num(lang, f.value, 3)}</span>
                </button>
              </li>
            ))}
          </ol>
          <Button icon={Scan} onClick={() => show(drawn)}>
            {c.whole}
          </Button>
        </>
      )}
    </>
  );
}
