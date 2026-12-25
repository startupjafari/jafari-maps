import { IconButton } from '@jafari/maps-ui';
import { ChevronRight, EyeOff } from 'lucide-react';
import { useLang } from '../../i18n';
import { weatherDict } from '../../i18n/weather';
import { layerIcon } from '../../lib/icons';
import { go, useNav } from '../../lib/nav';
import { showOnly } from '../layers/store';
import { ScaleKey } from './ScaleKey';
import { useForecasts } from './store';
import { speaker } from './TimeDock';
import { Issue } from './Timeline';
import { quantity } from './words';

/** Keys of more layers than this would hide the map. */
const KEYS = 2;

/** Over the map while a forecast is on it: nobody should take it for what is outside now. */
export function WeatherBar() {
  const lang = useLang();
  const c = weatherDict[lang];
  const on = useForecasts();
  const open = useNav((n) => n.panel === 'weather');
  const l = speaker(on);
  if (!l || open) return null;
  const names = on.map((x) => quantity(x, c, lang));
  const Icon = layerIcon(l.icon);
  return (
    <section className="over" aria-label={c.bar}>
      <div className="over__head">
        <button type="button" className="over__open" aria-label={c.settings(names.join(', '))} onClick={() => go({ panel: 'weather' })}>
          <Icon size={18} aria-hidden />
          <span>{names.join(', ')}</span>
          <ChevronRight size={16} aria-hidden />
        </button>
        <IconButton label={c.off} icon={EyeOff} onClick={() => showOnly(on, null)} />
      </div>
      {on.slice(0, KEYS).map((x) => (
        <ScaleKey key={x.id} layer={x} name={quantity(x, c, lang)} />
      ))}
      <Issue layer={l} late />
    </section>
  );
}
