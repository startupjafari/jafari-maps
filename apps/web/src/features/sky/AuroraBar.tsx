import { useEffect } from 'react';
import { Sparkles } from 'lucide-react';
import { useLang } from '../../i18n';
import { dayTime } from '../../i18n/plural';
import { spaceDict } from '../../i18n/space';
import { api } from '../../lib/api';
import type { CatalogLayer } from '../../lib/catalog';
import { useLoad } from '../../lib/data';
import { aheadText, fieldText, readStorms } from '../../lib/planned';
import { useNow } from '../layers/Fresh';
import { showOnly } from '../layers/store';
import { ScaleKey } from '../weather/ScaleKey';
import { useNearFuture } from '../weather/store';
import { Head } from './FlyersBar';
import './sky.css';

/** The index changes every three hours, its forecast twice a day. */
const AGAIN = 15 * 60_000;

/** Over the map while the oval is on it: what the colours are, for when, and how the magnetic field is. */
export function AuroraBar() {
  const l = useNearFuture().find((x) => x.theme === 'space');
  return l ? <Oval layer={l} /> : null;
}

function Oval({ layer: l }: { layer: CatalogLayer }) {
  const lang = useLang();
  const c = spaceDict[lang];
  const now = useNow();
  const at = l.raster!.times[0]!.at;
  const { data: s, reload } = useLoad('storms', (signal) => api<unknown>('/live/storms', { signal }).then(readStorms), { keep: true });
  useEffect(() => {
    const timer = setInterval(reload, AGAIN);
    return () => clearInterval(timer);
  }, [reload]);
  const ahead = s ? aheadText(s.ahead, c, lang) : '';
  return (
    <section className="over" aria-label={c.aurora}>
      <Head icon={Sparkles} title={c.aurora} off={c.auroraOff} onOff={() => showOnly([l], null)} />
      <ScaleKey layer={l} name={c.probability} />
      <p className="muted small over__hint">{at < now - 60_000 ? c.over(dayTime(lang, at)) : c.modelled(dayTime(lang, at))}</p>
      {/* Without an answer there are no words about it: the oval says enough. */}
      {(s?.now || ahead) && (
        <dl className="storms">
          {s?.now && (
            <div>
              <dt>{s.now.predicted ? c.nowPredicted : c.now}</dt>
              <dd>{fieldText(s.now, c)}</dd>
            </div>
          )}
          {ahead && (
            <div>
              <dt>{c.ahead}</dt>
              <dd>{ahead}</dd>
            </div>
          )}
        </dl>
      )}
      {s && [s.now, ...s.ahead].some((w) => w?.storm) && <p className="muted small over__hint">{c.scale}</p>}
    </section>
  );
}
