import type { LegendEntry } from '../../lib/catalog';

export interface Scale {
  /** As the description of the source writes it, `m/s`. */
  unit: string;
  /** `from`: where the colour begins; `null` for the one that has no beginning. */
  steps: { color: string; from: number | null }[];
}

const NUMBER = '([−-]?\\d+(?:\\.\\d+)?)';
const FORMS = [new RegExp(`^${NUMBER}…${NUMBER} (\\S.*)$`), new RegExp(`^≥ ${NUMBER}() (\\S.*)$`), new RegExp(`^below ()${NUMBER} (\\S.*)$`)];
const value = (s: string | undefined) => (s ? Number(s.replace('−', '-')) : null);

/** The server names the colours of a model by their bounds, always in one form. Anything else is shown as a list. */
export function scaleOf(legend: readonly LegendEntry[]): Scale | null {
  const steps: Scale['steps'] = [];
  let unit: string | null = null;
  for (const { color, names } of legend) {
    const m = FORMS.map((f) => f.exec(names.en ?? '')).find(Boolean);
    if (!m || (unit !== null && m[3] !== unit)) return null;
    unit = m[3]!;
    steps.push({ color, from: value(m[1]) });
  }
  const from = steps.map((s) => s.from);
  // Only the first may have no beginning; the rest go up.
  if (unit === null || steps.length < 2 || from.some((v, i) => i > 0 && (v === null || v <= (from[i - 1] ?? -Infinity)))) return null;
  return { unit, steps };
}

/** Which bounds are written: all of them do not fit under many colours. */
export function labelled(steps: Scale['steps']): boolean[] {
  const first = steps.findIndex((s) => s.from !== null);
  const every = Math.ceil(steps.length / 8);
  return steps.map((s, i) => s.from !== null && (i - first) % every === 0);
}
