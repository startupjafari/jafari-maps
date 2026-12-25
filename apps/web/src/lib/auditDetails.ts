import type { Dict } from '../i18n/ru';

export interface DetailsText {
  words: Dict['admin']['audit'];
  roles: Dict['auth']['roles'];
  bytes(v: number): string;
  date(v: string): string;
  /** What a code of an error means, when the interface knows it. */
  problem(code: string): string | undefined;
}

const some = <T>(all: object, key: unknown, or: T) => (typeof key === 'string' && Object.hasOwn(all, key) ? ((all as Record<string, unknown>)[key] as string) : or);

/** What the journal keeps about an action, in words. An unknown key stays as the server wrote it: nothing is hidden. */
export function auditDetails(d: Record<string, unknown>, t: DetailsText): string {
  const { keys, values } = t.words;
  const one = (key: string, v: unknown): string => {
    if (key === 'role') return some(t.roles, v, String(v));
    if (key === 'error') return t.problem(String(v)) ?? String(v);
    if (key === 'action') return some(t.words.actions, v, String(v));
    if (key === 'bytes' && typeof v === 'number') return t.bytes(v);
    if (['expires_at', 'since', 'until'].includes(key) && typeof v === 'string') return t.date(v);
    if (typeof v === 'object' && v) return JSON.stringify(v);
    return key === 'fields' ? some(keys, v, String(v)).toLocaleLowerCase() : some(values, v, String(v));
  };
  return Object.entries(d)
    .flatMap(([given, v]): string[] => {
      // `from` is a version in most entries, but a time in those about tracks.
      const moment = typeof v === 'string' && /^\d{4}-\d\d-\d\dT/.test(v);
      const key = moment ? ({ from: 'since', to: 'until' }[given] ?? given) : given;
      const label = some(keys, key, key);
      // Off is as much news as on.
      if (key === 'enabled' && typeof v === 'boolean') return [v ? label : t.words.off];
      // Nothing was given, or nothing was refused: not worth a word.
      if (v === null || v === undefined || v === false || v === '' || (Array.isArray(v) && !v.length)) return [];
      if (v === true) return [label];
      if (Array.isArray(v)) return [`${label}: ${v.map((x) => one(key, x)).join(', ')}`];
      if (typeof v === 'object') return [`${label} (${auditDetails(v as Record<string, unknown>, t) || '—'})`];
      return [`${label}: ${one(key, v)}`];
    })
    .join('; ');
}

/** What the action was done to. The inner ids of people and keys tell a reader nothing. */
export const auditTarget = (target: string | null): string => (!target || /^[0-9a-f]{32}$/.test(target) ? '' : target);
