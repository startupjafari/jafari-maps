import type { Dict } from '../i18n/ru';

export interface DetailsText {
  words: Dict['admin']['audit'];
  roles: Dict['auth']['roles'];
  bytes(v: number): string;
  date(v: string): string;
}

const some = <T>(all: object, key: unknown, or: T) => (typeof key === 'string' && Object.hasOwn(all, key) ? ((all as Record<string, unknown>)[key] as string) : or);

/** What the journal keeps about an action, in words. An unknown key stays as the server wrote it: nothing is hidden. */
export function auditDetails(d: Record<string, unknown>, t: DetailsText): string {
  const { keys, values } = t.words;
  const one = (key: string, v: unknown): string => {
    if (key === 'role') return some(t.roles, v, String(v));
    if (key === 'bytes' && typeof v === 'number') return t.bytes(v);
    if (key === 'expires_at' && typeof v === 'string') return t.date(v);
    if (typeof v === 'object' && v) return JSON.stringify(v);
    return key === 'fields' ? some(keys, v, String(v)).toLocaleLowerCase() : some(values, v, String(v));
  };
  return Object.entries(d)
    .flatMap(([key, v]): string[] => {
      const label = some(keys, key, key);
      // Nothing was given, or nothing was refused: not worth a word.
      if (v === null || v === undefined || v === false || v === '' || (Array.isArray(v) && !v.length)) return [];
      if (v === true) return [label];
      if (Array.isArray(v)) return [`${label}: ${v.map((x) => one(key, x)).join(', ')}`];
      if (typeof v === 'object') return [`${label} (${auditDetails(v as Record<string, unknown>, t) || '—'})`];
      return [`${label}: ${one(key, v)}`];
    })
    .join('; ');
}
