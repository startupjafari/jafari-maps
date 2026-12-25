import { Button, IconButton, Range, Segmented, Select, State } from '@jafari/maps-ui';
import { CloudOff, Crosshair, EyeOff } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useLang } from '../../i18n';
import { weatherDict } from '../../i18n/weather';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { layerIcon } from '../../lib/icons';
import { go } from '../../lib/nav';
import { freeCentre } from '../../map/controller';
import { Choice } from '../Choice';
import { SourceLine } from '../layers/Fresh';
import { followCatalog, opacityOf, refreshCatalog, setOpacity, showOnly, useCatalog, useOpacities } from '../layers/store';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ScaleKey } from './ScaleKey';
import { fieldOf, modelsOf, useForecasts } from './store';
import { Issue, Timeline } from './Timeline';
import { WindSection } from './WindSection';
import { hintOf, quantity, TIER } from './words';

const ORDER = ['temperature', 'precipitation', 'wind', 'gusts', 'humidity', 'pressure', 'clouds', 'snow'];
const place = (l: CatalogLayer) => (ORDER.indexOf(fieldOf(l)) + ORDER.length + 1) % (ORDER.length + 1);

/** The forecast of a model: what is shown, for what time, what the colours mean, and how old it is. */
export default function WeatherSheet({ onClose }: { onClose(): void }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const { catalog, error } = useCatalog((s) => s);
  useEffect(followCatalog, []);
  const models = modelsOf(catalog?.layers ?? []);
  const on = useForecasts();
  const [picked, setPicked] = useState<string | null>(null);
  const model = [on[0]?.source?.id, picked, ...models.keys()].find((id): id is string => !!id && models.has(id));
  const all = (model && models.get(model)) || [];
  return (
    <Sheet id="weather" title={c.title} onClose={onClose} actions={<IconButton label={c.off} icon={EyeOff} disabled={!on.length} onClick={() => showOnly(on, null)} />}>
      {!catalog ? (
        error && error.code !== 'preparing' ? (
          <Failure error={error} retry={() => void refreshCatalog()} />
        ) : (
          <ListSkeleton rows={6} />
        )
      ) : !all.length ? (
        <State icon={CloudOff} title={c.none} text={c.noneText} />
      ) : (
        <>
          {models.size > 1 && (
            <div className="pad">
              <Select
                label={c.model}
                value={model!}
                options={[...models].map(([id, ls]) => ({ value: id, label: nameOf(ls[0]!.source?.names ?? {}, lang, ls[0]!.source?.name ?? id) }))}
                onChange={(id) => {
                  // The same quantity of the other model, if it has it.
                  const same = on[0] && models.get(id)?.find((x) => fieldOf(x) === fieldOf(on[0]!));
                  setPicked(id);
                  showOnly(on, same ?? null);
                }}
              />
            </div>
          )}
          <Model key={model} layers={all} on={on} />
        </>
      )}
    </Sheet>
  );
}

function Model({ layers, on }: { layers: readonly CatalogLayer[]; on: readonly CatalogLayer[] }) {
  const lang = useLang();
  const c = weatherDict[lang];
  const opacities = useOpacities();
  const l = on[0];
  const tiers = layers.filter((x) => TIER.test(fieldOf(x)));
  const whole = layers.find((x) => fieldOf(x) === 'clouds');
  // The tiers stand behind the whole cover, if the server has it.
  const tiles = [...(whole ? layers.filter((x) => !tiers.includes(x)) : layers)].sort((a, b) => place(a) - place(b));
  const cloudy = !!whole && !!l && (l === whole || tiers.includes(l));
  const show = (id: string) => showOnly([...layers, ...on], layers.find((x) => x.id === id) ?? null);
  const source = (l ?? layers[0]!).source;
  const about = nameOf((l ?? layers[0]!).about, lang, '');
  return (
    <>
      <div className="section">
        <Choice label={c.what} value={(cloudy ? whole : l)?.id ?? null} items={tiles.map((x) => ({ id: x.id, label: quantity(x, c, lang), hint: hintOf(x, c), icon: layerIcon(x.icon) }))} onChange={show} />
        {cloudy && tiers.length > 0 && <Segmented label={c.tiers} value={l.id} options={[whole, ...tiers].map((x) => ({ value: x.id, label: c.tier[fieldOf(x)] ?? quantity(x, c, lang) }))} onChange={show} />}
        {on.length > 1 && <p className="muted small">{c.also(on.slice(1).map((x) => quantity(x, c, lang)).join(', '))}</p>}
        {!l && <p className="muted small">{c.choose}</p>}
      </div>
      {l ? (
        <div className="section">
          <Timeline layer={l} />
          <Issue layer={l} />
          <ScaleKey layer={l} />
          <Range label={c.opacity} value={opacityOf(l, opacities)} min={0.1} max={1} step={0.1} text={`${Math.round(opacityOf(l, opacities) * 100)}\u00A0%`} onChange={(v) => setOpacity(l.id, v)} />
          <WindSection layer={l} layers={layers} />
        </div>
      ) : (
        <div className="section">
          <Issue layer={layers[0]!} />
        </div>
      )}
      <div className="section">
        <Button block icon={Crosshair} onClick={() => go({ panel: 'here', here: freeCentre() })}>
          {c.centre}
        </Button>
        {l && <p className="muted small hint">{c.click}</p>}
      </div>
      <div className="section">
        <h3>{c.about}</h3>
        <p className="muted small">{about || c.calculation}</p>
        {source && <SourceLine source={source} />}
      </div>
    </>
  );
}
