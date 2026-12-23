import { Switch } from '@jafari/maps-ui';
import { useT } from '../../i18n';
import { useDataset } from '../../lib/data';
import { usePhone } from '../../lib/media';
import { useSession } from '../../lib/session';
import { settings, useSettings } from '../../lib/settings';
import { DatasetFacts } from '../DatasetFacts';
import { Sheet } from '../Sheet';

export default function AboutSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const phone = usePhone();
  const serverVersion = useSession((s) => s.serverVersion);
  const recent = useSettings((s) => s.recent);
  const dataset = useDataset();
  return (
    <Sheet id="about" title={t.menu.title} onClose={onClose}>
      {dataset && (
        <div className="section">
          <h3>{t.data.title}</h3>
          <DatasetFacts dataset={dataset} />
        </div>
      )}
      <div className="section">
        <h3>{t.here.title}</h3>
        <p className="muted">{t.here.hint}</p>
      </div>
      {!phone && (
        <div className="section">
          <h3>{t.menu.keyboard}</h3>
          <dl className="keys">
            <dt>
              <kbd>/</kbd>
            </dt>
            <dd>{t.menu.keys.search}</dd>
            <dt>
              <kbd>Esc</kbd>
            </dt>
            <dd>{t.menu.keys.close}</dd>
            <dt>
              <kbd>←</kbd> <kbd>↑</kbd> <kbd>→</kbd> <kbd>↓</kbd>
            </dt>
            <dd>{t.menu.keys.move}</dd>
            <dt>
              <kbd>+</kbd> <kbd>−</kbd>
            </dt>
            <dd>{t.menu.keys.zoom}</dd>
          </dl>
        </div>
      )}
      <div className="section">
        <h3>{t.search.title}</h3>
        <Switch label={t.menu.recent} hint={t.menu.recentHint} checked={recent} onChange={(on) => settings.set({ recent: on })} />
      </div>
      {serverVersion && <p className="section muted small">Jafari Maps. {t.menu.version(serverVersion)}</p>}
    </Sheet>
  );
}
