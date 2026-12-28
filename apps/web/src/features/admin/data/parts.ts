import type { Dict } from '../../../i18n/ru';
import { picturesDict } from '../../../i18n/pictures';
import { type Job, partOf } from '../../../lib/datacenter';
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

/** The same codes of a file of pictures: nobody answered anything there. */
export const pictureProblem = (t: Dict, lang: 'kk' | 'ru' | 'en', code: string | null): string => {
  const own = picturesDict[lang].problems;
  return code && Object.hasOwn(own, code) ? own[code]! : problem(t, code);
};
export const isPictureFile = (file: string | null | undefined) => !!file && /\.sqlite$/.test(file);
export const jobName = (t: Dict, lang: 'kk' | 'ru' | 'en', kind: Job['kind']) => (kind === 'pictures' ? picturesDict[lang].job : kind === 'cells' ? picturesDict[lang].cellsJob : (t.admin.center.job[kind] ?? kind));
