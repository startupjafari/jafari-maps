import type { JafariMap } from '@jafari/maps';
import { describe, expect, it, vi } from 'vitest';
import type { Happening } from '../command/model';
import { readHistory } from './ask-history';
import REQUESTS from './requests.json';
import { samplesOf } from './samples';
import type { Doing } from './turns';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const { drawn, honest, Player } = await import('./history');

const DAY = 86_400_000;
const NOW = Date.UTC(2026, 11, 26);
const event = (o: Partial<Happening> & { at: number }): Happening => ({ id: `${o.source}/${o.at}`, source: 'usgs', object: `${o.at}`, kind: 'earthquake', level: 'info', value: 3, names: {}, position: [70, 45], observed: o.at, status: 'current', also: [], ...o });

const asked: unknown[] = [];
vi.mock('./history', async (original) => ({ ...(await original<object>()), history: async (...a: unknown[]) => void asked.push(a.slice(0, 3)), stormHistory: async () => void asked.push('storms') }));
const run = async (text: string) => {
  asked.length = 0;
  await readHistory(text, 'ru', null)?.({} as Doing);
  return asked[0];
};

describe('what asks for a history', () => {
  it.each([
    ['покажи землетрясения за месяц', ['earthquake', 30, null]],
    ['Покажи землетрясения за последние 10 дней', ['earthquake', 10, null]],
    ['землетрясения за неделю в Японии', ['earthquake', 7, 'Японии']],
    ['пожары за неделю', ['fire', 7, null]],
    ['пожары в Австралии за две недели', ['fire', 14, 'Австралии']],
    ['история землетрясений Турции', ['earthquake', 30, 'Турции']],
    ['бір айдағы жер сілкіністерін көрсет', ['earthquake', 30, null]],
    ['соңғы 7 күндегі өрттер', ['fire', 7, null]],
    ['Қазақстандағы апталық өрттер', ['fire', 7, 'Қазақстандағы']],
    ['show earthquakes over the last month', ['earthquake', 30, null]],
    ['fires in Australia for the past week', ['fire', 7, 'Australia']],
    ['timeline of earthquakes in Japan', ['earthquake', 30, 'Japan']],
    ['как двигался ураган', 'storms'],
    ['дауыл қалай қозғалды', 'storms'],
    ['how did the hurricane move', 'storms'],
  ])('%s', async (text, what) => expect(await run(text)).toEqual(what));
});

describe('what others read', () => {
  it.each(REQUESTS.map((r) => r.text))('%s', (text) => expect(readHistory(text, 'ru', null)).toBeNull());
  it.each([
    'землетрясения в Японии', 'сколько землетрясений за месяц?', 'самое сильное землетрясение за неделю', 'сколько пожаров за сутки в Казахстане', 'следи за землетрясениями', 'сообщи, если за день будет пожар рядом со складом', 'почему происходят землетрясения', 'отчёт о пожарах за неделю',
    'погода за неделю', 'где сейчас ураганы?', 'what was the strongest earthquake this week', 'айдағы ең күшті жер сілкінісі', 'расскажи о землетрясениях мира', 'продажи за месяц', 'как прошёл день на планете', 'что было на планете за сутки',
  ])('%s', (text) => expect(readHistory(text, 'ru', null)).toBeNull());
  it('examples', () => {
    for (const lang of ['ru', 'kk', 'en'] as const) for (const s of samplesOf(lang)) expect(readHistory(s.text, lang, null)).toBeNull();
  });
});

describe('how many days there really are', () => {
  it('all of them', () => {
    const month = Array.from({ length: 300 }, (_, i) => event({ at: NOW - i * 0.1 * DAY }));
    expect(honest(month, 30, NOW)).toEqual({ from: NOW - 30 * DAY, days: 30 });
    expect(honest(month, 7, NOW).days).toBe(7);
  });
  it('a source of one country does not make the world older', () => {
    const world = Array.from({ length: 900 }, (_, i) => event({ source: 'world', at: NOW - (i / 900) * 1.4 * DAY }));
    const area = Array.from({ length: 50 }, (_, i) => event({ source: 'area', at: NOW - (i / 50) * 5 * DAY }));
    expect(honest([...world, ...area], 7, NOW).days).toBe(1);
    // In that country it is the main one.
    expect(honest([...world.slice(0, 40), ...area], 7, NOW).days).toBe(5);
  });
});

describe('the clock', () => {
  const events = [event({ at: NOW - 3 * DAY, value: 4 }), event({ at: NOW - 2 * DAY, value: 6.5 }), event({ at: NOW - DAY, value: 5 })];
  it('counts and remembers the strongest one', () => {
    const calls: number[] = [];
    const map = { setOverlay: vi.fn(), setOverlayTime: (_: string, at: number) => void calls.push(at), camera: () => ({ zoom: 5, center: [0, 0] }) } as unknown as JafariMap;
    const p = new Player({ kind: 'earthquake', events, from: NOW - 4 * DAY, to: NOW, days: 4, cut: false }, false);
    p.attach(map);
    expect(p.state.get()).toMatchObject({ n: 0, best: null, playing: false });
    p.show(NOW - 2.5 * DAY);
    expect(p.state.get()).toMatchObject({ n: 1, best: events[0] });
    p.show(NOW + DAY);
    expect(p.state.get()).toMatchObject({ n: 3, best: events[1], at: NOW });
    p.show(NOW - 9 * DAY);
    expect(p.state.get()).toMatchObject({ n: 0, best: null, at: NOW - 4 * DAY });
    expect(calls).toHaveLength(4);
    expect(p.bars.reduce((a, b) => a + b)).toBe(3);
    p.detach();
    expect(map.setOverlay).toHaveBeenLastCalledWith('nano-history', null);
  });
  it('only strong events send a wave', () => {
    const o = drawn({ kind: 'earthquake', events });
    expect(o.waves!.map((w) => w > 0)).toEqual([false, true, true]);
    expect(o.widths![1]).toBeGreaterThan(o.widths![0]!);
  });
});
