import type { Dict } from '../../../i18n/ru';
import { partOf } from '../../../lib/datacenter';
import { sourceName } from '../../../lib/sources';

export const partName = (t: Dict, file: string) => {
  const { part, source } = partOf(file);
  return `${t.admin.center.parts[part]}${source ? `, ${sourceName(source)}` : ''}`;
};
export const nameOf = (names: { kk?: string; ru?: string; en?: string } | undefined, lang: 'kk' | 'ru' | 'en', id: string) => names?.[lang] ?? names?.en ?? id;

/** What went wrong, by the code of mappackage or of the server. */
export function problem(t: Dict, code: string | null): string {
  const { center, updates, sources } = t.admin;
  const all: Record<string, string> = { ...sources.problems, ...updates.problems, ...center.problems };
  return (code && all[code]) || center.problems.unknown;
}
