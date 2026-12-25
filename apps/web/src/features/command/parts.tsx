import { Button, Note, State, Status, type StatusTone } from '@jafari/maps-ui';
import { Activity, Building2, Cloud, Flame, House, LogIn, type LucideIcon, Waves, Wind } from 'lucide-react';
import type { ReactNode } from 'react';
import { useLang, useT } from '../../i18n';
import { unitName } from '../../i18n/units';
import { nameOf } from '../../lib/catalog';
import { explain } from '../../lib/errors';
import { Cyclone, Volcano } from '../../lib/icons';
import { useFormat } from '../../lib/format';
import { relative } from '../../lib/freshness';
import { openAuth } from '../auth/store';
import type { EventSource, Happening, Kind, Level, Rule } from './model';
import { type Poll, useServerNow, useWords } from './store';

/** The picture here and the sign on the map. */
export const KIND_ICONS: Record<Kind, readonly [LucideIcon, string]> = {
  earthquake: [Activity, 'quake'], fire: [Flame, 'fire'], flood: [Waves, 'wave'], weather: [Cloud, 'wind'], air: [Wind, 'sensor'], infrastructure: [Building2, 'building'], internal: [House, 'info'], storm: [Cyclone, 'cyclone'], volcano: [Volcano, 'volcano'],
};
const TONES: Record<Level, StatusTone> = { info: 'neutral', warning: 'warning', critical: 'danger' };

export function LevelTag({ level }: { level: Level }) {
  return <Status tone={TONES[level]}>{useWords().levels[level]}</Status>;
}

const capital = (s: string, lang: string) => s && s[0]!.toLocaleUpperCase(lang) + s.slice(1);

/** A number of a rule with its unit: `61,3 МВт`. */
export function useMeasure() {
  const lang = useLang();
  const f = useFormat();
  return (v: number, unit: string | null) => `${f.number(v, 1).replace(/^-/, '\u2212')}${unit ? `\u00A0${unitName(unit, lang)}` : ''}`;
}

/** What has happened in a few words of ours: names in the sources are in English or say only where. */
export function useTitle(sources: readonly EventSource[]) {
  const t = useT();
  const w = useWords();
  const lang = useLang();
  const f = useFormat();
  const measure = useMeasure();
  return (e: Pick<Happening, 'kind' | 'value' | 'source'>): string => {
    if (e.value === null) return w.one[e.kind];
    if (e.kind === 'earthquake') return t.catalog.quake.of(f.number(e.value, 1).replace(/^-/, '\u2212'));
    const rule = sources.find((s) => s.id === e.source)?.rule;
    if (!rule) return w.one[e.kind];
    const value = measure(e.value, rule.unit);
    // Heat is not a fire yet, and the title must not say so; wind and dust are named by what is measured.
    if (e.kind === 'fire') return `${w.one.fire}, ${value}`;
    const name = nameOf(rule.names, lang, '');
    return name ? `${capital(name, lang)}: ${value}` : `${w.one[e.kind]}: ${value}`;
  };
}

/** The steps of our own rule, in words. */
export function useRuleText() {
  const w = useWords();
  const lang = useLang();
  const measure = useMeasure();
  return (r: Rule) => {
    const name = nameOf(r.names, lang, r.prop);
    const [first, ...rest] = r.steps;
    if (!first) return `${name}.`;
    // The lowest step of a scale that goes under zero is "everything else".
    const steps = [...(first[0] <= 0 && rest.length ? rest : r.steps).map(([from, level]) => w.step(w.levels[level], measure(from, r.unit))), ...(first[0] <= 0 && rest.length ? [w.below(w.levels[first[1]])] : [])];
    return `${name}: ${steps.join(', ')}.`;
  };
}

/** What is on the screen is old, and why. Nothing when all is well. */
export function Trouble({ poll }: { poll: Pick<Poll<unknown>, 'error' | 'data' | 'at'> }) {
  const w = useWords();
  const t = useT();
  const lang = useLang();
  const now = useServerNow();
  if (!poll.error || poll.data === undefined) return null;
  const since = relative(poll.at, t, lang, now);
  return (
    <div className="pad" role="status">
      <Note tone="warning">{poll.error.code === 'offline' ? w.offline(since) : w.failed(explain(poll.error).title, since)}</Note>
    </div>
  );
}

export function SignIn({ text }: { text: string }) {
  const w = useWords();
  const t = useT();
  return (
    <State
      icon={LogIn}
      title={w.signIn}
      text={text}
      action={
        <Button variant="primary" icon={LogIn} onClick={openAuth}>
          {t.menu.signIn}
        </Button>
      }
    />
  );
}

/** Rows of a list that fills its part of the window. */
export const Rows = ({ label, busy, children }: { label: string; busy?: boolean; children: ReactNode }) => (
  <ul className="command__list" aria-label={label} aria-busy={busy || undefined}>
    {children}
  </ul>
);
