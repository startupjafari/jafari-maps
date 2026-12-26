import { fold } from './own-find';
import { forms } from './plan';

/** A name in the words has its case; the name on the map has none. */
const bare = (s: string) => fold(s.replace(/\s*\(.*\)$/, ''));
export const same = (a: string, b: string) => forms(a).some((x) => forms(b).some((y) => bare(x) === bare(y)));
