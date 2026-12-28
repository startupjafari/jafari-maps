import { Button, Range, Segmented } from '@jafari/maps-ui';
import { Earth, EyeOff, Globe, Map as Plan, MoveDown, MoveUp } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { go, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore, mapArea } from '../../map/controller';
import { Choice } from '../Choice';
import { Sheet } from '../Sheet';
import { say } from './api';
import { baseOf, useBody, useWords, whole } from './body';
import { groupIcon } from './groups';
import { Details, Fold } from './LayerDetails';
import { Moment } from './Moment';
import { able, useBodyMap } from './sdk';
import { FlyOver, LookAtEarth } from './Stand';
import { putBase } from './store';
import { useAmount } from './words';

/** The picture of the ground, the light on it, globe or plane, the sides of the body the eye does not reach by itself, and flights. */
export default function ViewSheet({ onClose }: { onClose(): void }) {
  const c = useWords();
  const lang = useLang();
  const map = useBodyMap();
  const flies = able(map, 'flight') || able(map, 'setBodyInSky');
  const { dataset, id, layers } = useBody();
  const amount = useAmount();
  const chosen = useNav((n) => n.bodyLayers);
  const [more, setMore] = useState(false);
  const bases = layers.filter((l) => l.base);
  const base = baseOf(layers, chosen);
  const flat = useNav((n) => n.flat);
  const [times, setTimes] = useState(() => map?.relief().exaggeration ?? 1);
  const at = useStore(cameraStore, (x) => `${x.center[0].toFixed(2)} ${x.center[1].toFixed(2)}`).split(' ').map(Number) as [number, number];
  const box = mapArea();
  const far = whole([180, 0], Math.min(box.width, box.height));
  const show = (lon: number, lat: number, zoom = far.zoom) => map?.flyTo({ ...far, center: [lon, lat], zoom });
  return (
    <Sheet id="view" title={c.view.title} onClose={onClose}>
      {base && (
        <section className="themes">
          <h3>{c.layers.base}</h3>
          {bases.length > 1 && (
            <Choice
              rows
              label={c.layers.base}
              value={base.id}
              onChange={(x) => putBase(bases.find((l) => l.id === x)!, layers)}
              items={bases.map((l) => ({ id: l.id, label: say(l.names, lang, l.id), hint: l.resolution_m ? c.layers.perPixel(amount(l.resolution_m, 'm')) : undefined, icon: groupIcon(l.group) }))}
            />
          )}
          <Fold label={c.layers.about(say(base.names, lang, base.id))} open={more} onOpen={() => setMore(!more)}>
            <Details layer={base} on />
          </Fold>
        </section>
      )}
      <Moment />
      <div className="section">
        <h3>{c.view.shape}</h3>
        <Segmented
          label={c.view.shape}
          value={flat ? 'flat' : 'globe'}
          onChange={(v) => go({ flat: v === 'flat' })}
          options={[
            { value: 'globe', label: c.view.globe, icon: Globe },
            { value: 'flat', label: c.view.flat, icon: Plan },
          ]}
        />
      </div>
      <div className="section">
        <h3>{c.view.sides}</h3>
        <div className="tiles">
          <Button icon={Earth} disabled={!map} onClick={() => show(0, 0)}>
            {c.view.near[id] ?? c.view.zero}
          </Button>
          <Button icon={EyeOff} disabled={!map} onClick={() => show(180, 0)}>
            {c.view.far[id] ?? c.view.opposite}
          </Button>
          <Button icon={MoveUp} disabled={!map} onClick={() => show(0, 90, far.zoom + 2)}>
            {c.view.north}
          </Button>
          <Button icon={MoveDown} disabled={!map} onClick={() => show(0, -90, far.zoom + 2)}>
            {c.view.south}
          </Button>
        </div>
      </div>
      {dataset.terrain && (
        <div className="section">
          <Range
            label={c.view.higher}
            value={times}
            min={1}
            max={3}
            step={0.5}
            text={times === 1 ? c.view.asIs : `×${num(lang, times, 1)}`}
            onChange={(v) => {
              setTimes(v);
              map?.setRelief({ exaggeration: v });
            }}
          />
          <p className="muted small">{times === 1 ? c.view.tilt : c.view.raised}</p>
        </div>
      )}
      {flies && (
        <div className="section">
          <h3>{c.fly.title}</h3>
          <div className="tiles">
            <FlyOver />
            <LookAtEarth at={at} />
          </div>
        </div>
      )}
    </Sheet>
  );
}
