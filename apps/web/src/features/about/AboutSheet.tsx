import { Select, Switch } from '@jafari/maps-ui';
import { useEffect } from 'react';
import { useLang, useT } from '../../i18n';
import { can, datasets, useDataset } from '../../lib/data';
import { refine } from '../../lib/nav';
import { usePhone } from '../../lib/media';
import { useSession } from '../../lib/session';
import { settings, useSettings } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { frameOf, isWorld, useWorld } from '../../lib/world';
import { framing, useMap } from '../../map/controller';
import { StarCredit } from '../atmosphere/StarCredit';
import { Countries } from '../world/Countries';
import { DatasetFacts, TerrainCredit } from '../DatasetFacts';
import { LayerSources } from '../layers/LayerCredits';
import { Sheet } from '../Sheet';
import { creditAsked } from './store';

export default function AboutSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const phone = usePhone();
  const serverVersion = useSession((s) => s.serverVersion);
  const mode = useSession((s) => s.mode);
  const recent = useSettings((s) => s.recent);
  const dataset = useDataset();
  const lang = useLang();
  const usable = (useStore(datasets, (d) => d.list) ?? []).filter((d) => can(d, 'tiles'));
  const info = useWorld();
  const map = useMap();
  // Runs after the sheet has put its scroll at the top.
  const asked = useStore(creditAsked, (s) => s.asked);
  useEffect(() => {
    if (!asked) return;
    document.getElementById(asked)?.scrollIntoView({ block: 'start' });
    creditAsked.set({ asked: null });
  }, [asked]);
  return (
    <Sheet id="about" title={t.menu.title} heading={
        serverVersion && (
          <p className="muted">
            Jafari Maps. {t.menu.version(serverVersion)}
            {mode && <span className="cap">{`${t.mode.title}: ${t.mode[mode].toLocaleLowerCase()}`}</span>}
          </p>
        )
      } onClose={onClose}>
      {dataset && (
        <div className="section">
          <h3>{t.data.title}</h3>
          <DatasetFacts dataset={dataset} />
          {usable.length > 1 && !isWorld(dataset) && (
            <Select
              label={t.view.dataset}
              value={dataset.id}
              options={usable.map((d) => ({ value: d.id, label: d.names?.[lang] ?? d.id }))}
              onChange={(id) => {
                refine({ dataset: id, camera: null });
                datasets.set({ current: usable.find((d) => d.id === id) ?? dataset, home: null });
              }}
            />
          )}
        </div>
      )}
      {info && isWorld(dataset) && (
        <div className="section">
          <h3>{t.world.countries}</h3>
          <Countries info={info} onGo={(m) => map?.fitBounds(frameOf(m), { padding: framing(32) })} />
        </div>
      )}
      {dataset?.terrain && <TerrainCredit dataset={dataset} />}
      <LayerSources />
      <StarCredit />
      {phone ? (
        <div className="section">
          <h3>{t.here.title}</h3>
          <p className="muted">{t.here.hint}</p>
        </div>
      ) : (
        <div className="section">
          <h3>{t.menu.keyboard}</h3>
          <dl className="keys">
            {(
              [
                [['/'], t.menu.keys.search],
                [['Esc'], t.menu.keys.close],
                [['+', '−'], t.menu.keys.zoom],
                [['←', '→'], t.menu.keys.move],
              ] as const
            ).map(([keys, does]) => (
              <div key={does}>
                <dt>
                  {keys.map((k) => (
                    <kbd key={k}>{k}</kbd>
                  ))}
                </dt>
                <dd>{does}</dd>
              </div>
            ))}
          </dl>
          <p className="muted small">
            {t.here.title}: {t.here.hint.toLowerCase()}
          </p>
        </div>
      )}
      <div className="section">
        <Switch label={t.menu.recent} hint={t.menu.recentHint} checked={recent} onChange={(on) => settings.set({ recent: on })} />
      </div>
    </Sheet>
  );
}
