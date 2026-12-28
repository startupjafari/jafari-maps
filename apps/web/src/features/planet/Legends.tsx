import { IconButton } from '@jafari/maps-ui';
import { ChevronRight, X } from 'lucide-react';
import { useLang } from '../../i18n';
import { go, useNav } from '../../lib/nav';
import { say } from './api';
import { useShown, useWords } from './body';
import { Legend } from './Legend';
import { putAway } from './store';
import { useSunShines } from './SunOnBody';
import '../weather/weather.css';

/** Plates on the right: what the colours on the map mean, whatever sheet is open. */
export function Legends() {
  const lang = useLang();
  const c = useWords();
  // Its own legend is in the sheet, right beside.
  const open = useNav((n) => n.panel === 'layers' || n.panel === 'missions');
  const { data } = useSunShines();
  const even = useNav((n) => n.even);
  const shown = useShown().filter((s) => s.layer.legend && s.opacity > 0).reverse();
  if (open || !shown.length) return null;
  return (
    <div className="overs overs--body">
      {shown.map(({ layer: l }) => {
        const name = say(l.names, lang, l.id);
        return (
          <section key={l.id} className="over" aria-label={name}>
            <div className="over__head">
              <button type="button" className="over__open" onClick={() => go({ panel: 'layers' })}>
                <span>{name}</span>
                <ChevronRight size={16} aria-hidden />
              </button>
              {!l.base && <IconButton label={c.layers.off(name)} icon={X} size={18} onClick={() => putAway(l.id)} />}
            </div>
            <Legend layer={l} short />
            {l.caveat && <p className="over__hint small muted">{say(l.caveat, lang)}</p>}
          </section>
        );
      })}
      {data && !even && <p className="over over__hint small muted">{c.time.even}</p>}
    </div>
  );
}
