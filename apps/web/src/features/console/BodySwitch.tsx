import { IconButton } from '@jafari/maps-ui';
import { Earth, Moon, Orbit } from 'lucide-react';
import { useLang } from '../../i18n';
import { bodiesDict } from '../../i18n/bodies';
import { bodyOf, datasets } from '../../lib/data';
import { toBody, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';

/** Bodies the product has a map for. Without its data the switch tells how to put them in. */
const OFFERED = ['moon'];
const ICONS: Record<string, typeof Moon> = { earth: Earth, moon: Moon };

/** One button for every other body: from the Earth to the Moon and back. */
export function BodySwitch({ tool }: { tool?: boolean }) {
  const c = bodiesDict[useLang()];
  const now = useNav((n) => n.body) ?? 'earth';
  const installed = useStore(datasets, (s) => s.bodies);
  const others = [...new Set(['earth', ...OFFERED, ...installed.map(bodyOf)])].filter((b) => b !== now);
  return others.map((b) => {
    const Icon = ICONS[b] ?? Orbit;
    const name = c.names[b] ?? b;
    const press = () => toBody(b === 'earth' ? null : b);
    if (!tool) return <IconButton key={b} id={`body-${b}`} label={c.go[b] ?? name} icon={Icon} onClick={press} />;
    return (
      <button key={b} type="button" id={`body-${b}`} className="mode mode--body" aria-label={c.go[b] ?? name} data-tip={c.go[b] ?? name} onClick={press}>
        <Icon size={20} aria-hidden />
        <span>{name}</span>
      </button>
    );
  });
}
