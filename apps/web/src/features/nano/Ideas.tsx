import { BookOpen, CloudSun, Landmark, type LucideIcon, Moon, MoonStar, Rocket, ShieldAlert, Snowflake, Sunset, Tornado, Activity, Wind } from 'lucide-react';
import type { CSSProperties } from 'react';
import { useLang } from '../../i18n';
import { type Idea, ideasDict, type WorldIdea } from '../../i18n/nano-ideas';
import type { Place } from './facts';
import { show } from './show';

const PLACE: readonly [Idea, LucideIcon, string][] = [['tomorrow', CloudSun, '#f5b942'], ['risk', ShieldAlert, '#ff7a6b'], ['night', MoonStar, '#8f7bff'], ['story', BookOpen, '#35c99a'], ['sunset', Sunset, '#ff9b54'], ['air', Wind, '#6ca8ff']];
const WORLD: readonly [WorldIdea, LucideIcon, string][] = [['quakes', Activity, '#ff7a6b'], ['storms', Tornado, '#6ca8ff'], ['cold', Snowflake, '#7fd4ff'], ['night', Moon, '#8f7bff'], ['launches', Rocket, '#f5b942'], ['wonders', Landmark, '#35c99a']];
const TOWNS = new Set(['city', 'town', 'village']);

/** The next requests, a press each. `place`: about it; without one, about the planet. */
export default function Ideas({ place, asked }: { place: Place | undefined; asked: string }) {
  const d = ideasDict[useLang()];
  const about = place && TOWNS.has(place.class);
  const list = about ? PLACE.map(([id, icon, hue]) => ({ id, icon, hue, label: d.place[id][0], text: d.place[id][1](place.name) })) : WORLD.map(([id, icon, hue]) => ({ id, icon, hue, label: d.world[id][0], text: d.world[id][1] }));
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
