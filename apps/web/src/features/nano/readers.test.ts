import { expect, it, vi } from 'vitest';
import { readDay } from './ask-day';
import { readFilm } from './ask-film';
import { readHistory } from './ask-history';
import { readMine } from './ask-mine';
import { readSite } from './ask-site';
import { readStory } from './ask-story';
import { readWatch } from './ask-watch';
import { readNear } from './ask-near';
import { readRoad } from './ask-road';
import { readFleet } from './ask-fleet';
import { readRisk } from './ask-risk';
import { readSky } from './ask-sky';
import { readBiz } from './ask-biz';
import { readLand } from './ask-land';
import { readSheet } from './ask-sheet';
import { readDeck } from './ask-deck';
import { readSelf } from './ask-self';
import type { Language } from '@jafari/maps';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

/** "Tell me about" a country is a story, and the words about any other place: both begin in `readStory`. */
const READERS = { readFilm, readWatch, readDay, readMine, readSite, readStory, readHistory, readNear, readRoad, readFleet, readRisk, readSky, readBiz, readLand, readSheet, readDeck, readSelf };
/** Every phrase that was collected for the other kinds of requests. */
const sets = import.meta.glob<{ text: string; lang: Language; want?: string[] }[]>('./*.json', { eager: true, import: 'default' });

it('requests to the map and questions are not taken by the kinds that came later', () => {
  const taken: string[] = [];
  let n = 0;
  for (const list of Object.values(sets)) {
    if (!Array.isArray(list)) continue;
    for (const a of list) {
      if (typeof a?.text !== 'string') continue;
      n++;
      for (const [name, read] of Object.entries(READERS)) if (read(a.text, a.lang, null) && !(name === 'readStory' && a.want?.some((w) => w.startsWith('about ') || w.startsWith('fly '))) && !(name === 'readHistory' && /за неделю/.test(a.text))) taken.push(`${name}: ${a.text}`);
    }
  }
  expect(n).toBeGreaterThan(200);
  expect(taken.join("\n")).toBe("");
}, 30_000);
