import { forms, type Plan } from './plan';
import type { Question } from './questions';

/* What has come of a request beside what was to come: for the exams of the requests. */
const plain = (s: string) => s.toLowerCase().replace(/ё/g, 'е').normalize('NFD').replace(/(?<=[a-z])[\u0300-\u036f]/g, '').normalize('NFC');
const same = (a: string, b: string) => plain(a) === plain(b);

export interface Came {
  is: string;
  of: string | null;
  places: string[];
  /** Days from today, of a question about the weather. */
  day?: number;
}
export const ofPlan = (p: Plan): Came => ({ is: p.do === 'report' || p.do === 'route' || p.do === 'compare' ? p.do : p.places.length > 1 ? 'tour' : p.topic ? 'show' : 'fly', of: p.topic, places: p.places });
export function ofQuestion(q: Question): Came {
  const places = 'names' in q ? q.names : 'where' in q && q.where ? [q.where] : [];
  const of = q.is === 'weather' ? q.about : q.is === 'cities' || q.is === 'lands' ? q.by : q.is === 'count' ? q.topic : q.is === 'why' ? `${q.id}` : null;
  return { is: q.is, of, places, ...('day' in q && { day: q.day }) };
}
/** "weather:rain@1 Рим|Rome": of this and in this place, tomorrow. A day is looked at only when it is told. */
export function fits(want: string, c: Came | null): boolean {
  if (!c) return want === 'none';
  if (want.startsWith('read:') || c.is.startsWith('read:')) return want === c.is;
  const [, is, of, day, rest] = /^([a-z]+)(?::(\w+|\*))?(?:@(\d))?(?: (.*))?$/.exec(want)!;
  if (day && Number(day) !== c.day) return false;
  if (is !== c.is || (of && of !== '*' && of !== c.of)) return false;
  // What was not asked for is not to be put on the map.
  if (!of && c.of && ['compare', 'tour'].includes(is!)) return false;
  if (of === '*' && rest === undefined) return true;
  // Some one place, whichever it is.
  if (rest === '*') return c.places.length === 1;
  const many = /^(\d)\+$/.exec(rest ?? '');
  if (many) return c.places.length >= Number(many[1]);
  if (rest === undefined) return ['cities', 'lands', 'quake', 'why', 'move', 'light', 'summits', 'hello', 'thanks', 'help', 'none'].includes(is!) || !c.places.length;
  const names = rest ? rest.split(';') : [];
  const fit = (places: string[]) => places.length === names.length && names.every((n, i) => forms(places[i]!).some((f) => n.split('|').some((x) => same(f, x))));
  // The way there is as long as the way back.
  return fit(c.places) || (is === 'far' && fit([...c.places].reverse()));
}
