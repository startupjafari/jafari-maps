import type { LayerGroup } from '@jafari/maps';
import { Button, Segmented, Select, Switch } from '@jafari/maps-ui';
import { Globe, Map as MapIcon, Monitor, Moon, Sun } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { can, datasets, useDataset } from '../../lib/data';
import { refine } from '../../lib/nav';
import { type Settings, settings, useSettings } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { cameraStore, mapState, useMap } from '../../map/controller';
import { Sheet } from '../Sheet';

const GROUPS: readonly LayerGroup[] = ['poi', 'buildings', 'labels', 'transit', 'landcover'];

export default function ViewSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const map = useMap();
  const s = useSettings((x) => x);
  const list = useStore(datasets, (d) => d.list);
  const dataset = useDataset();
  const tilted = useStore(cameraStore, (c) => c.pitch > 0);
  const usable = (list ?? []).filter((d) => can(d, 'tiles'));
  const set = (patch: Partial<Settings>) => settings.set(patch);
  return (
    <Sheet id="view" title={t.view.title} onClose={onClose}>
      <div className="pad stack">
        <div className="jm-field">
          <span className="jm-field__label">{t.view.theme}</span>
          <Segmented
            label={t.view.theme}
            value={s.theme}
            onChange={(theme) => set({ theme })}
            options={[
              { value: 'system', label: t.view.system, icon: Monitor },
              { value: 'dark', label: t.view.dark, icon: Moon },
              { value: 'light', label: t.view.light, icon: Sun },
            ]}
          />
        </div>
        <Button disabled={!map} onClick={() => map?.easeTo({ pitch: tilted ? 0 : 55, zoom: tilted ? map.camera().zoom : Math.max(15.5, map.camera().zoom) }, 500)}>
          {tilted ? t.view.flat : t.view.tilt}
        </Button>
        <div>
          <h3 className="jm-field__label">{t.view.show}</h3>
          <Switch
            label={t.view.buildings3d}
            hint={t.view.buildings3dHint}
            checked={s.buildings3d && s.groups.buildings}
            disabled={!s.groups.buildings}
            onChange={(on) => {
              set({ buildings3d: on });
              map?.setBuildings3d(on);
            }}
          />
          {GROUPS.map((g) => (
            <Switch
              key={g}
              label={t.view[g]}
              checked={s.groups[g]}
              onChange={(on) => {
                set({ groups: { ...s.groups, [g]: on } });
                mapState.get().map?.setGroupVisible(g, on);
              }}
            />
          ))}
        </div>
        <div className="jm-field">
          <span className="jm-field__label">{t.view.projection}</span>
          <Segmented
            label={t.view.projection}
            value={s.projection}
            onChange={(projection) => {
              set({ projection });
              map?.setProjection(projection);
            }}
            options={[
              { value: 'mercator', label: t.view.mercator, icon: MapIcon },
              { value: 'globe', label: t.view.globe, icon: Globe },
            ]}
          />
        </div>
        {usable.length > 1 && dataset && (
          <Select
            label={t.view.dataset}
            value={dataset.id}
            options={usable.map((d) => ({ value: d.id, label: d.names?.[lang] ?? d.id }))}
            onChange={(id) => {
              refine({ dataset: id, camera: null });
              datasets.set({ current: usable.find((d) => d.id === id) ?? dataset });
            }}
          />
        )}
      </div>
    </Sheet>
  );
}
