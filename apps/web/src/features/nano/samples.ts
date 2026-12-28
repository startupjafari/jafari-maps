import type { Language } from '@jafari/maps';
import { nanoDict } from '../../i18n/nano';
import { type Known, PEAKS, type Plan, WONDERS } from './plan';

export type Ready = Plan | { names: string; list: readonly Known[] };

const SAMPLES: readonly ['quakes' | 'peaks' | 'fires' | 'compare' | 'wonders' | 'satellites', Omit<Plan, 'places'> | readonly Known[], Record<Language, string[]>?][] = [
  // The names of the places in the examples, so that these need no model.
  ['quakes', { do: 'show', topic: 'quakes' }, { ru: ['Япония'], kk: ['Жапония'], en: ['Japan'] }],
  ['peaks', PEAKS],
  ['fires', { do: 'show', topic: 'fires' }],
  ['wonders', WONDERS],
  ['compare', { do: 'compare', topic: null }, { ru: ['Алматы', 'Астана'], kk: ['Алматы', 'Астана'], en: ['Almaty', 'Astana'] }],
  ['satellites', { do: 'show', topic: 'satellites' }],
];

export const samplesOf = (lang: Language): { text: string; ready: Ready }[] =>
  SAMPLES.map(([id, what, places]) => {
    const text = nanoDict[lang].samples[id];
    return { text, ready: 'do' in what ? { ...what, places: places?.[lang] ?? [] } : { names: text, list: what } };
  });

/** An example word for word, in any language: it may come back from a list or a link. */
export const sampleOf = (text: string): Ready | undefined => (['ru', 'kk', 'en'] as const).flatMap(samplesOf).find((s) => s.text === text)?.ready;
