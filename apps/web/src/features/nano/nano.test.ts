import { discOf } from './Waiting';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nanoDict } from '../../i18n/nano';
import type { Happening } from '../command/model';
import type { Hit } from '../../lib/api';
import { bestForm, calledSo, likeliest, squareAround } from './facts';
import { forms, guess, topicOf, understand } from './plan';
import { apart, heading, layersOf, near, shotsOf } from './show';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const signal = new AbortController().signal;
const answer = (status: number, body: unknown) => vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify(body), { status })));
afterEach(() => vi.unstubAllGlobals());

describe('simple requests without a model', () => {
  it.each([
    ['Покажи землетрясения', { do: 'show', places: [], topic: 'quakes' }],
    ['лети в Париж', { do: 'fly', places: ['Париж'], topic: null }],
    ['Сравни Алматы и Астану', { do: 'compare', places: ['Алматы', 'Астана'], topic: null }],
    ['Where is it burning now?', { do: 'show', places: [], topic: 'fires' }],
    ['Отчёт', { do: 'report', places: [], topic: null }],
    ['Отчёт по Шымкенту', { do: 'report', places: ['Шымкент'], topic: null }],
    ['Түнгі шамдар', { do: 'show', places: [], topic: 'night' }],
    ['покажи мне', null],
    ['', null],
  ])('%s', (text, plan) => expect(guess(text)).toEqual(plan));

  it('knows the topic of each example of its own words', () => {
    for (const lang of ['ru', 'kk', 'en'] as const) {
      expect(topicOf(nanoDict[lang].samples.quakes)).toBe('quakes');
      expect(topicOf(nanoDict[lang].samples.fires)).toBe('fires');
      expect(topicOf(nanoDict[lang].samples.satellites)).toBe('satellites');
    }
  });
});

describe('what Jafari Nano says', () => {
  it('is taken, and a topic that stands in the words is added', async () => {
    answer(200, { plan: { do: 'fly', places: ['Мьюзенберг'], topic: null }, ms: 900 });
    expect(await understand('как там землетрясения в мьюзенберге поживают', 'ru', signal)).toEqual({ plan: { do: 'show', places: ['Мьюзенберг'], topic: 'quakes' }, ms: 900, down: false });
  });
  it('does not turn a report into something else', async () => {
    answer(200, { plan: { do: 'show', places: ['Париж'], topic: 'heritage' }, ms: 900 });
    expect((await understand('Париж туралы есеп', 'kk', signal)).plan).toEqual({ do: 'report', places: ['Париж'], topic: null });
  });
  it('is done without when it does not answer', async () => {
    answer(503, { error: { code: 'assistant_unavailable' } });
    expect(await understand('лети скорей в Мьюзенберг', 'ru', signal)).toEqual({ plan: { do: 'fly', places: ['Мьюзенберг'], topic: null }, ms: null, down: true });
  });
  it('is not waited for when every word is known', async () => {
    answer(500, {});
    for (const [text, plan] of [
      ['Лети в Рим', { do: 'fly', places: ['Рим'], topic: null }],
      ['Маршрут в Алматы из Астаны', { do: 'route', places: ['Астана', 'Алматы'], topic: null }],
      ['Weather in Bosnia and Herzegovina', { do: 'show', places: ['Bosnia and Herzegovina'], topic: 'weather' }],
      ['Астанадан Алматыға маршрут', { do: 'route', places: ['Астана', 'Алматы'], topic: null }],
      ['Столица Австралии', { do: 'fly', places: ['Канберра'], topic: null }],
      ['Берлин против Мюнхена', { do: 'compare', places: ['Берлин', 'Мюнхен'], topic: null }],
      ['Погода в Ростове на Дону', { do: 'show', places: ['Ростов-на-Дону'], topic: 'weather' }],
      ['Спасибо большое!', null],
    ] as const) expect(await understand(text, 'ru', signal), text).toEqual({ plan, ms: null, down: null });
    expect(fetch).not.toHaveBeenCalled();
  });
  it('hears of the last request only when these words go on from it', async () => {
    const last = { text: 'Погода в Риме', plan: { do: 'show', places: ['Рим'], topic: 'weather' } } as const;
    const told = async (text: string) => {
      answer(200, { plan: { do: 'show', places: ['Мадрид'], topic: 'weather' }, ms: 900 });
      const { plan } = await understand(text, 'ru', signal, { ...last, plan: { ...last.plan, places: ['Рим'] } });
      return [plan, JSON.parse(String(vi.mocked(fetch).mock.calls[0]![1]!.body)).before];
    };
    expect(await told('то же самое, только для столицы Испании')).toEqual([{ do: 'show', places: ['Мадрид'], topic: 'weather' }, last]);
    expect((await told('хм, замок бы увидеть'))[1]).toBeUndefined();
  });
  it('is mended by the words of the request', async () => {
    const mended = async (text: string, plan: object) => {
      answer(200, { plan, ms: 900 });
      return (await understand(text, 'ru', signal)).plan;
    };
    // A topic that no word tells of, a place that nobody has named, the wrong topic of a known word.
    expect(await mended('покажите-ка барселону', { do: 'show', places: ['Барселона'], topic: 'air' })).toMatchObject({ places: ['Барселона'] });
    expect(await mended('хм, интересненько', { do: 'show', places: ['Россия'], topic: null })).toBeNull();
    expect(await mended('дует ли ветер на каспии', { do: 'show', places: ['Каспий'], topic: 'rain' })).toEqual({ do: 'show', places: ['Каспий'], topic: 'wind' });
    // What is meant and not named is taken from the model.
    expect(await mended('столица Франции', { do: 'fly', places: ['Париж'], topic: null })).toEqual({ do: 'fly', places: ['Париж'], topic: null });
    expect(await mended('дорога из берлина до праги займёт сколько', { do: 'compare', places: ['Берлин', 'Прага'], topic: 'weather' })).toEqual({ do: 'route', places: ['Берлин', 'Прага'], topic: null });
  });
});

describe('the flight', () => {
  const from = { center: [71, 51] as [number, number], zoom: 11 };
  it('goes the short way round the planet', () => {
    expect(near([-170, 0], 175)).toEqual([190, 0]);
    expect(near([170, 0], -175)).toEqual([-190, 0]);
  });
  it('shows the planet before a dive far away, and not for a neighbour', () => {
    const far = shotsOf({ at: [-74, 40.7], class: 'city', bounds: null }, from, false);
    expect([far.length, far[0]!.zoom! < 3, far[0]!.pitch]).toEqual([3, true, 0]);
    expect(shotsOf({ at: [73, 49.8], class: 'city', bounds: null }, from, false)).toHaveLength(2);
  });
  it('knows where the road leads', () => {
    expect(heading([0, 0], [1, 0])).toBeCloseTo(90);
    expect(heading([0, 0], [0, -1])).toBeCloseTo(180);
    expect(heading([0, 0], [-1, 0])).toBeCloseTo(270);
  });
  it('makes one stop of a swarm', () => {
    const e = (id: string, lon: number) => ({ id, position: [lon, 0] }) as unknown as Happening;
    expect(apart([e('a', 0), e('b', 1), e('c', 20), e('d', 40), e('e', 60)], 3).map((x) => x.id)).toEqual(['a', 'c', 'd']);
  });
  it('takes no layers without data', () => {
    const l = (id: string, status: string) => ({ id, status, closed: false }) as never;
    expect(layersOf('floods', [l('glofas-floods', 'empty'), l('gibs-observed-floods', 'current')]).map((x) => x.id)).toEqual(['gibs-observed-floods']);
  });
});

it('a square is as wide as it is said to be', () => {
  const [w, s, e, n] = squareAround([76.9, 43.2], 20);
  expect((n - s) * 111.32).toBeCloseTo(20);
  expect((e - w) * 111.32 * Math.cos((43.2 * Math.PI) / 180)).toBeCloseTo(20);
});

it('a mountain comes before a shop of its name', () => {
  const h = (c: string, score: number) => ({ id: c, class: c, score }) as Hit;
  expect(likeliest([h('mall', 0.859), h('peak', 0.838)])!.class).toBe('peak');
  expect(likeliest([h('mall', 1), h('city', 0.8)])!.class).toBe('mall');
  expect(likeliest([])).toBeUndefined();
});

it('takes the known place for a word in another case, and leaves a name that only looks like one', () => {
  const h = (name: string, c: string, score: number) => ({ id: name + c, name, class: c, score }) as Hit;
  const known = [h('Астана', 'city', 0.943), h('Париж', 'city', 0.944), h('Алматы', 'city', 0.935), h('Сочи', 'city', 0.915), h('Баку', 'city', 0.944), h('Осло', 'city', 0.943), h('Орал', 'city', 0.9)];
  // As the server of the world answers: the word itself finds something alike.
  const alike: Record<string, Hit[]> = {
    Астаны: [h('Объездная Астаны', 'trunk', 0.81), h('Astaani', 'village', 0.804)], Астане: [h('Астане', 'town', 0.875)], Парижа: [h('Parija', 'village', 0.921)], Бак: [h('Баку', 'city', 0.898)], Соча: [h('Socha', 'town', 0.853), h('Соча', 'river', 0.841)], Осл: [h('Осло', 'city', 0.898)],
  };
  const best = (word: string) => {
    const words = forms(word);
    return likeliest(bestForm(words, words.map((w) => alike[w] ?? known.filter((k) => k.name === w))))?.name;
  };
  for (const [word, name] of [['Астаны', 'Астана'], ['Астане', 'Астана'], ['Парижа', 'Париж'], ['Алматыға', 'Алматы'], ['Сочи', 'Сочи'], ['Баку', 'Баку'], ['Осло', 'Осло'], ['Орал', 'Орал']]) expect(best(word!), word).toBe(name);
});

it('finds the name in a word with an ending', () => {
  for (const [word, name] of [['Астану', 'Астана'], ['Астане', 'Астана'], ['Париже', 'Париж'], ['Шымкенту', 'Шымкент'], ['Астанада', 'Астана'], ['Қазақстандағы', 'Қазақстан'], ['Дубае', 'Дубай'], ['Афинах', 'Афины'], ['Филиппин', 'Филиппины'], ['Новой Зеландии', 'Новая Зеландия'], ['Нижнем Новгороде', 'Нижний Новгород'], ['Южной Корее', 'Южная Корея'], ['Японии', 'Япония'], ['Казани', 'Казань'], ['Алматыға', 'Алматы']])
    expect(forms(word!), word).toContain(name);
  expect(forms('Рим')).toEqual(['Рим']);
});

describe('the planet that waits', () => {
  const flat = (r: number) => ({ camera: () => ({ center: [10, 20], zoom: 1.7, bearing: 0, pitch: 0 }) as never, project: ([x]: readonly number[]) => (x === 10 ? [640, 266] : [640 - r, 266]) as [number, number], unproject: () => [-60, 20] as [number, number] });
  it('has lights round it only when its edge is seen', () => {
    expect(discOf(flat(218), 1280, 720)).toEqual({ x: 640, y: 266, r: 218 });
    expect(discOf(flat(5000), 1280, 720)).toBeNull();
    expect(discOf(flat(NaN), 1280, 720)).toBeNull();
  });
});

it('a country is not taken for a town that is called almost so', () => {
  const hit = (name: string, cls: string, score: number) => ({ id: name, name, class: cls, score, position: [0, 0], bbox: null }) as unknown as Hit;
  const hits = [hit('Бразилиа', 'city', 0.95), hit('Бразилия', 'country', 0.94)];
  expect(calledSo(['Бразилия'], true, hits)?.class).toBe('country');
  // Asked in another language than that of the map.
  expect(calledSo(['Brazil'], true, hits)?.class).toBe('country');
  expect(calledSo(['Бразилиа'], false, hits)).toBeUndefined();
  expect(calledSo(['Париж'], false, [hit('Париж', 'city', 0.99), hit('Парижская', 'station', 0.9)])).toBeUndefined();
});
