import { expect, it, vi } from 'vitest';
import type { Language } from '@jafari/maps';
import { ideasDict } from '../../i18n/nano-ideas';
import { readTalk } from './dialogue';
import { readSimply } from './plan';
import { readQuestionText } from './questions';
import { sampleOf } from './samples';
import { READERS } from './show';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

/** What a request comes to by the rules alone: a button must not need the model. */
function comes(text: string, lang: Language): string {
  if (sampleOf(text)) return 'sample';
  const reader = READERS.find((r) => r(text, lang, null));
  if (reader) return reader.name;
  const talk = readTalk(text, null);
  if (talk) return talk.do === 'plan' ? `plan ${talk.plan.topic ?? ''} ${talk.plan.places.join(';')}${talk.light ? ' light' : ''}` : talk.do;
  const q = readQuestionText(text);
  if (q) return `${q.is} ${'where' in q ? q.where : ''}`;
  const { sure, plan } = readSimply(text);
  return `${sure ? 'plan' : 'unsure'} ${plan?.topic ?? ''} ${plan?.places.join(';')}`;
}
const RIGHT = {
  place: { tomorrow: /^weather (?:Астана|Astana)$/, risk: /^risk (?:Астана|Astana)$|readRisk/, night: /light$/, story: /readStory|^about/, sunset: /readSky/, air: /^plan air (?:Астана|Astana)$/ },
  world: { quakes: /^plan quakes $/, storms: /^plan storms $/, cold: /^cities/, night: /^plan night $/, launches: /^plan launches $/, wonders: /^sample$/ },
};

it.each(['ru', 'kk', 'en'] as const)('every button asks for what it says: %s', (lang) => {
  const town = lang === 'en' ? 'Astana' : 'Астана';
  const d = ideasDict[lang];
  const wrong = [
    ...Object.entries(d.place).map(([id, [, text]]) => [text(town), RIGHT.place[id as keyof typeof RIGHT.place]] as const),
    ...Object.entries(d.world).map(([id, [, text]]) => [text, RIGHT.world[id as keyof typeof RIGHT.world]] as const),
  ].flatMap(([text, want]) => (want.test(comes(text, lang)) ? [] : [`${text} → ${comes(text, lang)}`]));
  expect(wrong).toEqual([]);
});
