import type { LngLat, Shot } from '@jafari/maps';
import { describe, expect, it, vi } from 'vitest';
import REQUESTS from './requests.json';
import { samplesOf } from './samples';
import type { ReelScene } from './turns';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const { readFilm } = await import('./ask-film');
const { paced, plan, wrap } = await import('./film');

describe('what asks for a film', () => {
  it.each([
    'сохрани видео', 'Сохрани это как видео', 'сделай ролик', 'сделай вертикальный ролик для сторис', 'запиши видео показа', 'скачай видео', 'сделай из этого видео', 'бейнені сақта', 'осыны бейне етіп сақта', 'save the video', 'make a video of this', 'save it as a video', 'record a vertical video for stories',
    'сделай ролик о Японии', 'сними видео про вулканы мира', 'make a video about Japan',
  ])('%s', (text) => expect(readFilm(text, /[a-z]/.test(text) ? 'en' : 'ru', null)).toBeTypeOf('function'));
  it.each([...REQUESTS.map((r) => r.text), 'видео с камеры на перекрёстке', 'покажи видеокамеры', 'камеры Алматы', 'сделай презентацию о Казахстане', 'сохрани место', 'запиши заметку', 'бейнебақылау камералары', 'show video cameras', 'сделай отчёт', 'сохрани файл', 'create a report', 'клиники рядом'])('not: %s', (text) => {
    for (const lang of ['ru', 'kk', 'en'] as const) expect(readFilm(text, lang, null)).toBeNull();
  });
  it('examples', () => {
    for (const lang of ['ru', 'kk', 'en'] as const) for (const s of samplesOf(lang)) expect(readFilm(s.text, lang, null)).toBeNull();
  });
});

const scene = (key: string, shots: Shot[], turns?: number): ReelScene => ({ stop: { key, title: key, sub: '', facts: [], place: null }, shots: () => shots, turns });
const three: Shot[] = [{ zoom: 2, ms: 2000 }, { zoom: 10, ms: 3000 }, { zoom: 11, ms: 8000 }];
const from = { center: [0, 0] as LngLat, zoom: 2 };

describe('the time of a film', () => {
  it('the last look lasts as long as the phrase', () => {
    expect(paced(three, { scene: scene('a', three), pace: 1, voice: 0 })).toMatchObject({ at: 2000, turns: 0 });
    // Eleven seconds are there; the phrase of 14 s and its breath want 3.7 s more.
    expect(paced(three, { scene: scene('a', three), pace: 1, voice: 14_000 }).shots.at(-1)!.ms).toBe(11_700);
    expect(paced([{ ms: 1000 }], { scene: scene('w', [], 8000), pace: 1, voice: 12_000 }).turns).toBe(11_700);
  });
  it('is never longer than two minutes and keeps its beginning and its end', () => {
    const many = Array.from({ length: 20 }, (_, i) => scene(`${i}`, three));
    const out = plan(many, [], from);
    const total = out.reduce((n, t) => n + paced(three, t).shots.reduce((a, s) => a + s.ms!, 0), 0);
    expect(total).toBeLessThanOrEqual(120_000);
    expect([out[0]!.scene.stop.key, out.at(-1)!.scene.stop.key]).toEqual(['0', '19']);
    expect(plan(many.slice(0, 5), [], from).every((t) => t.pace === 1)).toBe(true);
  });
});

it('words in lines', () => {
  expect(wrap((s) => s.length, 'one two three four', 9, 3)).toEqual(['one two', 'three', 'four']);
  expect(wrap((s) => s.length, 'one two three four', 9, 2)).toEqual(['one two', 'three…']);
});
