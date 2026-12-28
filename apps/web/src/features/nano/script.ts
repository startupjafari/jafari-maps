import { deckDict } from '../../i18n/nano-deck';
import { load, save } from '../../lib/storage';
import { find } from './facts';
import type { Chapter, Doing } from './turns';

/** The show of the user: a line is a place and what is said there. Kept in this browser. */
export const MOST_LINES = 30;
export const loadScript = () => load('nano-script', (v): v is string => typeof v === 'string', '');
export const keepScript = (text: string) => save('nano-script', text.slice(0, 20_000));

export interface Scene {
  /** Empty: the whole planet. */
  place: string;
  words: string;
}
/** "Almaty — our office", "Almaty: our office", "— we are everywhere". A hyphen inside a name is no dash. */
export function readScript(text: string): Scene[] {
  return text.split(/\r?\n/).flatMap((line): Scene[] => {
    const s = line.replace(/^\s*\d{1,2}[.)]\s+/, '').trim();
    if (!s) return [];
    const m = /^(.{0,80}?)\s*(?:—|–|(?<=^|\s)-(?=\s)|:(?=\s))\s*(.*)$/u.exec(s);
    return [m ? { place: m[1]!.trim(), words: m[2]!.trim() } : { place: s, words: '' }];
  });
}

export async function playScript(text: string, d: Doing): Promise<void> {
  const w = deckDict[d.lang].script;
  const scenes = readScript(text);
  if (!scenes.length) return d.answer({ title: w.empty, text: w.emptyText });
  if (scenes.length > MOST_LINES) return d.answer({ title: w.many(MOST_LINES), text: '' });
  const lost: string[] = [];
  const load = (async () => {
    const out: Chapter[] = [];
    for (const s of scenes) {
      const place = s.place ? await find(s.place, d.lang, null, d.signal) : null;
      if (d.signal.aborted) return [];
      if (s.place && !place) lost.push(s.place);
      else out.push({ place, title: place?.name ?? w.title, sub: '', say: s.words, facts: [], far: !place });
    }
    return out;
  })();
  await load;
  // A show with a hole in it is worse than a word about it.
  if (lost.length) return d.answer({ title: w.lost(lost.join(', ')), text: w.lostText, view: (await import('./DeckViews')).ScriptView });
  await d.story(load);
}
