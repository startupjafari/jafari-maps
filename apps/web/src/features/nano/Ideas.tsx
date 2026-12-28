import { BookOpen, CircleDot, Globe, Orbit, Ruler, Sun, Thermometer, UsersRound, CloudSun, Landmark, type LucideIcon, Moon, MoonStar, Rocket, ShieldAlert, Snowflake, Sunset, Tornado, Activity, Wind } from 'lucide-react';
import type { CSSProperties } from 'react';
import { useLang } from '../../i18n';
import { type Idea, ideasDict, type WorldIdea } from '../../i18n/nano-ideas';
import { bodyDict } from '../../i18n/nano-body';
import { useStore } from '../../lib/store';
import { mapState } from '../../map/controller';
import type { Place } from './facts';
import { show } from './show';

const PLACE: readonly [Idea, LucideIcon, string][] = [['tomorrow', CloudSun, '#f5b942'], ['risk', ShieldAlert, '#ff7a6b'], ['night', MoonStar, '#8f7bff'], ['story', BookOpen, '#35c99a'], ['sunset', Sunset, '#ff9b54'], ['air', Wind, '#6ca8ff']];
const WORLD: readonly [WorldIdea, LucideIcon, string][] = [['quakes', Activity, '#ff7a6b'], ['storms', Tornado, '#6ca8ff'], ['cold', Snowflake, '#7fd4ff'], ['night', Moon, '#8f7bff'], ['launches', Rocket, '#f5b942'], ['wonders', Landmark, '#35c99a']];
/** The same of another body, by their names in its dictionary. */
const THERE: Record<string, readonly [LucideIcon, string]> = {
  size: [Ruler, '#6ca8ff'], heat: [Thermometer, '#ff9b54'], light: [Sun, '#f5b942'], made: [Landmark, '#35c99a'], over: [Rocket, '#8f7bff'], earth: [Globe, '#7fd4ff'],
  ice: [Snowflake, '#7fd4ff'], large: [CircleDot, '#35c99a'], crewed: [UsersRound, '#6ca8ff'], far: [Orbit, '#8f7bff'], phase: [Moon, '#f5b942'],
};
const TOWNS = new Set(['city', 'town', 'village']);

/** The next requests, a press each. `place`: about it; without one, about the planet. */
export default function Ideas({ place, asked }: { place: Place | undefined; asked: string }) {
  const lang = useLang();
  const d = ideasDict[lang];
  const body = useStore(mapState, (s) => s.world !== null);
  const about = place && TOWNS.has(place.class);
  const own = place ? Object.entries(bodyDict[lang].after).map(([id, [label, ask]]) => [id, label, ask(place.name)] as const) : Object.entries(bodyDict[lang].world).map(([id, [label, ask]]) => [id, label, ask] as const);
  const list = body ? own.map(([id, label, text]) => ({ id, icon: THERE[id]![0], hue: THERE[id]![1], label, text })) : about ? PLACE.map(([id, icon, hue]) => ({ id, icon, hue, label: d.place[id][0], text: d.place[id][1](place.name) })) : WORLD.map(([id, icon, hue]) => ({ id, icon, hue, label: d.world[id][0], text: d.world[id][1] }));
  return (
    <section className="ideas" aria-label={d.title}>
      <h3>{d.title}</h3>
      <ul>
        {list.filter((x) => x.text !== asked).map(({ id, icon: Icon, hue, label, text }, i) => (
          <li key={id}>
            <button type="button" style={{ '--hue': hue, '--i': i } as CSSProperties} data-tip={text} onClick={() => void show(text)}>
              <Icon size={20} aria-hidden />
              {label}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
