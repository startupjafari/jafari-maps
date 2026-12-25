import type { LayerGroup, Profile } from '@jafari/maps';
import { Button, Range, Segmented, Select } from '@jafari/maps-ui';
import { Box, Clapperboard, Globe, Map as MapIcon, Square } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { tourDict } from '../../i18n/tour';
import { viewDict } from '../../i18n/view';
import { can, datasets, useDataset } from '../../lib/data';
import { go, refine } from '../../lib/nav';
import { useFormat } from '../../lib/format';
import { type Settings, settings, STYLE_FACTS, useSettings, useStyle } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { isWorld } from '../../lib/world';
import { cameraStore, mapState, useMap } from '../../map/controller';
import { SkySection } from '../atmosphere/SkySection';
import { Sheet } from '../Sheet';
import { HeightLegend, HeightTile } from '../buildings/HeightColors';
import { ToggleTile } from '../ToggleTile';
import { SlopeLegend } from './SlopeLegend';
import { StylePicker } from './StylePicker';

const PROFILES: readonly Profile[] = ['performance', 'balanced', 'ultra'];
const GROUPS: readonly LayerGroup[] = ['poi', 'buildings', 'labels', 'transit', 'landcover'];
const RELIEF = ['shading', 'contours', 'surface', 'slopes'] as const;

export default function ViewSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const v = viewDict[lang];
  const show = tourDict[lang];
  const f = useFormat();
  const ofStyle = STYLE_FACTS[useStyle()].relief;
  const map = useMap();
  const s = useSettings((x) => x);
  const list = useStore(datasets, (d) => d.list);
  const dataset = useDataset();
  const tilted = useStore(cameraStore, (c) => c.pitch > 0);
  const usable = (list ?? []).filter((d) => can(d, 'tiles'));
  const first = useStore(mapState, (x) => x.profile);
  const set = (patch: Partial<Settings>) => settings.set(patch);
  return (
    <Sheet id="view" title={t.view.title} onClose={onClose}>
      <div className="section">
        <h3>{t.view.theme}</h3>
        <StylePicker />
      </div>
      <div className="section">
        <h3>{t.view.projection}</h3>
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
      <SkySection />
      <div className="section">
        <h3>{t.view.angle}</h3>
        <Segmented
          label={t.view.angle}
          value={tilted ? 'tilted' : 'above'}
          onChange={(v) => map?.easeTo(v === 'tilted' ? { pitch: 55, zoom: Math.max(15.5, map.camera().zoom) } : { pitch: 0 }, 500)}
          options={[
            { value: 'above', label: t.view.above, icon: Square },
            { value: 'tilted', label: t.view.tilted, icon: Box },
          ]}
        />
      </div>
      <div className="section">
        <h3>{t.view.show}</h3>
        <div className="tiles" role="group" aria-label={t.view.show}>
          {GROUPS.map((g) => (
            <ToggleTile
              key={g}
              label={t.view[g]}
              checked={s.groups[g]}
              onChange={(on) => {
                set({ groups: { ...s.groups, [g]: on } });
                mapState.get().map?.setGroupVisible(g, on);
              }}
            />
          ))}
          <ToggleTile
            label={t.view.buildings3d}
            hint={t.view.buildings3dHint}
            checked={s.buildings3d && s.groups.buildings}
            disabled={!s.groups.buildings}
            onChange={(on) => {
              set({ buildings3d: on });
              map?.setBuildings3d(on);
            }}
          />
          <HeightTile />
          <ToggleTile
            label={t.view.disputed}
            hint={t.view.disputedHint}
            checked={s.disputedDashed}
            onChange={(on) => {
              set({ disputedDashed: on });
              map?.setDisputedBorders(on ? 'dashed' : 'solid');
            }}
          />
        </div>
        <HeightLegend />
      </div>
      {dataset?.terrain && (
        <div className="section">
          <h3>{t.view.relief}</h3>
          <div className="tiles" role="group" aria-label={t.view.relief}>
            {RELIEF.map((k) => (
              <ToggleTile
                key={k}
                label={k === 'slopes' ? v.slopes : t.view[k]}
                hint={k === 'surface' ? t.view.buildings3dHint : ofStyle[k] ? v.partOf : k === 'slopes' ? v.slopesHint : undefined}
                checked={s.relief[k] || !!ofStyle[k]}
                // The engine keeps the globe smooth.
                disabled={k === 'surface' ? s.projection === 'globe' : ofStyle[k]}
                onChange={(on) => {
                  set({ relief: { ...s.relief, [k]: on } });
                  map?.setRelief({ [k]: on });
                }}
              />
            ))}
          </div>
          {s.relief.slopes && <SlopeLegend />}
          {s.projection !== 'globe' &&
            (s.relief.surface ? (
              <>
                <Range
                  label={v.exaggeration}
                  value={s.relief.exaggeration}
                  min={1}
                  max={3}
                  step={0.25}
                  text={s.relief.exaggeration === 1 ? v.trueHeight : `×${f.number(s.relief.exaggeration)}`}
                  onChange={(exaggeration) => {
                    set({ relief: { ...s.relief, exaggeration } });
                    map?.setRelief({ exaggeration });
                  }}
                />
                {s.relief.exaggeration > 1 && <p className="muted small">{v.exaggerated(f.number(s.relief.exaggeration))}</p>}
              </>
            ) : (
              <p className="muted small">{v.needsSurface}</p>
            ))}
        </div>
      )}
      <div className="section">
        <h3>{show.title}</h3>
        <p className="muted small">{v.tourText}</p>
        <Button icon={Clapperboard} onClick={() => go({ panel: 'tour' })}>
          {show.open}
        </Button>
      </div>
      <div className="section">
        <h3>{v.profile}</h3>
        <Segmented
          label={v.profile}
          value={s.profile}
          onChange={(profile) => {
            set({ profile });
            map?.setProfile(profile);
          }}
          options={PROFILES.map((p) => ({ value: p, label: v.profiles[p] }))}
        />
        <p className="muted small">
          {v.about[s.profile]}
          {(s.profile === 'performance') !== (first === 'performance') && ` ${v.edges}`}
        </p>
      </div>
      {usable.length > 1 && dataset && !isWorld(dataset) && (
        <div className="section">
          <Select
            label={t.view.dataset}
            value={dataset.id}
            options={usable.map((d) => ({ value: d.id, label: d.names?.[lang] ?? d.id }))}
            onChange={(id) => {
              refine({ dataset: id, camera: null });
              datasets.set({ current: usable.find((d) => d.id === id) ?? dataset, home: null });
            }}
          />
        </div>
      )}
    </Sheet>
  );
}
