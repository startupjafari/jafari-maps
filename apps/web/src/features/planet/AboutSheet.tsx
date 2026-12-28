import { Switch } from '@jafari/maps-ui';
import { useLang, useT } from '../../i18n';
import { usePhone } from '../../lib/media';
import { useSession } from '../../lib/session';
import { settings, useSettings } from '../../lib/settings';
import { Keys } from '../about/Keys';
import { StarCredit } from '../atmosphere/StarCredit';
import { datasetName } from '../DatasetFacts';
import { Sheet } from '../Sheet';
import { say } from './api';
import { useBody, useWords } from './body';
import { SourceFact } from './Source';
import { useAmount } from './words';

/** What the map of the body is made of, and by whom. */
export default function AboutSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const phone = usePhone();
  const recent = useSettings((s) => s.recent);
  const version = useSession((s) => s.serverVersion);
  const { id, dataset, body, radius, layers } = useBody();
  return (
    <Sheet id="about" title={t.menu.title} heading={version && <p className="muted">Jafari Maps. {t.menu.version(version)}</p>} onClose={onClose}>
      <div className="section">
        <h3>{t.data.title}</h3>
        <dl className="facts facts--flush">
          <div className="fact">
            <dt>{t.view.dataset}</dt>
            <dd>
              {datasetName(dataset, lang)}
              <span className="cap muted small jm-num">{t.menu.version(dataset.version)}</span>
            </dd>
          </div>
          <div className="fact">
            <dt>{c.about.system}</dt>
            <dd>
              {body.crs ?? c.noData}
              <span className="cap muted small">{c.bodies[id]?.system ?? c.about.sphere(amount(radius, 'm'))}</span>
            </dd>
          </div>
          <div className="fact">
            <dt>{c.about.heights}</dt>
            <dd>{c.bodies[id]?.heights ?? c.heights}</dd>
          </div>
        </dl>
      </div>
      <div className="section">
        <h3>{t.map.sources}</h3>
        <dl className="facts facts--flush sources">
          {layers.map((l) => (
            <div key={l.id} className="fact">
              <dt>{say(l.names, lang, l.id)}</dt>
              <dd>
                <SourceFact source={l.source} full />
              </dd>
            </div>
          ))}
          {dataset.attribution?.map((a) => (
            <div key={a.text} className="fact">
              <dt>{t.data.title}</dt>
              <dd>
                <SourceFact source={{ id: a.text, attribution: a.text, url: a.url }} />
              </dd>
            </div>
          ))}
        </dl>
      </div>
      <StarCredit />
      <div className="section">
        <h3>{phone ? t.here.title : t.menu.keyboard}</h3>
        {!phone && <Keys />}
        <p className="muted small">{phone ? c.about.touch : c.about.keys}</p>
      </div>
      <div className="section">
        <Switch label={t.menu.recent} hint={t.menu.recentHint} checked={recent} onChange={(on) => settings.set({ recent: on })} />
      </div>
    </Sheet>
  );
}
