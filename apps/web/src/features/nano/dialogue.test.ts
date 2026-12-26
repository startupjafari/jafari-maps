import type { Camera } from '@jafari/maps';
import { sunAt } from '@jafari/maps';
import { describe, expect, it, vi } from 'vitest';
import type { Language } from '@jafari/maps';
import { moveShots, WHOLE } from './camera';
import { readTalk } from './dialogue';
import type { Place } from './facts';
import { hourOf } from './light';
import type { Plan } from './plan';
import requests from './requests.json';
import type { Turn } from './turns';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const place = (name: string, cls = 'city'): Place => ({ name, at: [12, 42], class: cls, bounds: null, land: null });
const turn = (plan: Plan, places = plan.places.map((p) => place(p)), stops: Turn['stops'] = []): Turn => ({ text: 'x', plan, places, stops, answer: null });
const paris = turn({ do: 'fly', places: ['Париж'], topic: null });
const quakes = turn({ do: 'show', places: ['Япония'], topic: 'quakes' });
const world = turn({ do: 'show', places: [], topic: 'quakes' }, [], [{ key: 'e', title: 'M 6', sub: '', facts: [], place: place('M 6, Рабаул', 'event') }]);
const versus = turn({ do: 'compare', places: ['Алматы', 'Астана'], topic: null });
const road = turn({ do: 'route', places: ['Алматы', 'Астана'], topic: null });

describe('the camera', () => {
  it.each<[string, string[]]>([
    ['Ближе', ['closer']], ['подлети поближе', ['closer']], ['ещё чуть ближе, пожалуйста', ['closer']], ['zoom in', ['closer']], ['go closer', ['closer']], ['жақынырақ', ['closer']], ['жақындатшы', ['closer']],
    ['дальше', ['farther']], ['отдали камеру', ['farther']], ['zoom out a bit', ['farther']], ['алыстат', ['farther']],
    ['сверху', ['top']], ['вид сверху', ['top']], ['покажи с высоты птичьего полёта', ['top']], ["bird's eye view", ['top']], ['look from above', ['top']], ['үстінен көрсет', ['top']],
    ['повернись', ['turn']], ['поверни налево', ['turn']], ['turn around it', ['around']], ['rotate the map', ['turn']], ['бұрыл', ['turn']],
    ['облети вокруг', ['around']], ['а теперь вокруг', ['around']], ['айналып ұш', ['around']], ['orbit', ['around']],
    ['севернее', ['shift']], ['левее', ['shift']], ['немного на юг', ['shift']], ['move left', ['shift']], ['солтүстікке', ['shift']], ['сол жаққа жылжы', ['shift']],
    ['ближе и сверху', ['closer', 'top']], ['ал енді жоғарыдан', ['top']],
  ])('%s', (text, moves) => {
    for (const last of [null, paris]) {
      const t = readTalk(text, last);
      expect(t?.do === 'move' && t.moves.map((m) => m.to)).toEqual(moves);
    }
  });
  it('knows sides, angles and how far', () => {
    expect(readTalk('поверни налево', null)).toMatchObject({ moves: [{ to: 'turn', by: -60 }] });
    expect(readTalk('повернись назад', null)).toMatchObject({ moves: [{ to: 'turn', by: 180 }] });
    expect(readTalk('повернись на 90 градусов', null)).toMatchObject({ moves: [{ to: 'turn', by: 90 }] });
    expect(readTalk('повернись на север', null)).toMatchObject({ moves: [{ to: 'turn', side: 0 }] });
    expect([readTalk('чуть ближе', null), readTalk('намного ближе', null)]).toMatchObject([{ far: 0.5 }, { far: 2 }]);
  });

  const at = (c: Partial<Camera> = {}): Camera => ({ center: [30, 50], zoom: 12, bearing: 0, pitch: 45, ...c });
  const move = (c: Camera, moves: Parameters<typeof moveShots>[1], still = false) => moveShots(c, moves, 1, 1000, 800, still)?.[0] ?? null;
  it('never goes into space', () => {
    expect(move(at({ zoom: 2 }), [{ to: 'farther' }])!.zoom).toBe(WHOLE);
    expect(move(at({ zoom: WHOLE }), [{ to: 'farther' }])).toBeNull();
    expect(move(at({ zoom: 18 }), [{ to: 'closer' }])).toBeNull();
    // Whoever is nearer than the show goes stays there.
    expect(move(at({ zoom: 19 }), [{ to: 'closer' }])).toBeNull();
  });
  it('changes only what was asked for', () => {
    expect(move(at(), [{ to: 'closer' }])).toMatchObject({ center: [30, 50], zoom: 13.5, bearing: 0, pitch: 45 });
    expect(move(at(), [{ to: 'top' }])).toMatchObject({ zoom: 12, pitch: 0 });
  });
  it('goes along the ground as the screen or the world has it', () => {
    const north = move(at({ bearing: 90 }), [{ to: 'shift', side: 0 }])!.center!;
    expect([north[0], north[1] > 50]).toEqual([30, true]);
    // The camera looks east: right of it is the south.
    const right = move(at({ bearing: 90 }), [{ to: 'shift', side: 90, screen: true }])!.center!;
    expect(right[1]).toBeLessThan(50);
    expect(right[0]).toBeCloseTo(30);
  });
  it('turns the short way, and with less motion shows another side at once', () => {
    expect(move(at({ bearing: 170 }), [{ to: 'turn', side: 270 }])!.bearing).toBe(270);
    expect(move(at({ bearing: -170 }), [{ to: 'turn', side: 180 }])!.bearing).toBe(-180);
    expect(move(at({ pitch: 0 }), [{ to: 'around' }])).toMatchObject({ orbit: 360, pitch: 45 });
    expect(move(at(), [{ to: 'around' }], true)).toMatchObject({ bearing: 120, ms: 0 });
  });
});

describe('the light', () => {
  it.each([
    ['а теперь ночью', 'night'], ['ночью', 'night'], ['at night', 'night'], ['and at night?', 'night'], ['түнде', 'night'], ['покажи днём', 'day'], ['by day', 'day'], ['күндіз', 'day'], ['на закате', 'sunset'], ['күн батқанда', 'sunset'],
    ['на рассвете', 'sunrise'], ['at dawn', 'sunrise'], ['таңертең', 'sunrise'], ['как сейчас', null], ['қазір', null],
  ])('%s', (text, light) => expect(readTalk(text, paris)).toEqual({ do: 'light', light }));
  it('comes with a place or a topic as well', () => {
    expect(readTalk('покажи Рим ночью', null)).toEqual({ do: 'plan', plan: { do: 'fly', places: ['Рим'], topic: null }, known: [], light: 'night' });
    expect(readTalk('Paris at sunset', null)).toMatchObject({ plan: { places: ['Paris'] }, light: 'sunset' });
    expect(readTalk('а погода там ночью?', paris)).toMatchObject({ plan: { places: ['Париж'], topic: 'weather' }, light: 'night' });
    expect(readTalk('ночные огни', paris)).toBeNull();
  });
  it('is that of the place, within a day', () => {
    const now = Date.UTC(2026, 11, 26, 9);
    for (const at of [[71.4, 51.1], [-74, 40.7], [151.2, -33.9]] as const) {
      const up = (light: Parameters<typeof hourOf>[0]) => {
        const hour = hourOf(light, [...at], now);
        expect(hour.getTime() - now).toBeLessThanOrEqual(86_400_000);
        expect(hour.getTime()).toBeGreaterThanOrEqual(now);
        return sunAt(hour).elevation([...at]);
      };
      expect(up('night')).toBeLessThan(-17);
      expect(up('day')).toBeGreaterThan(11);
      expect(Math.abs(up('sunset') - 3)).toBeLessThan(3);
      expect(Math.abs(up('sunrise') - 3)).toBeLessThan(3);
    }
    // In Murmansk the Sun does not rise in December: the brightest there is.
    expect(sunAt(hourOf('day', [33, 69], now)).elevation([33, 69])).toBeGreaterThan(-6);
  });
});

describe('what the words go on from', () => {
  const plan = (text: string, last: Turn) => {
    const t = readTalk(text, last);
    return t?.do === 'plan' ? t.plan : t;
  };
  it.each([
    ['а Рим?', 'Рим'], ['а в Казахстане?', 'Казахстане'], ['Рим ше?', 'Рим'], ['ал Римде ше?', 'Римде'], ['what about Rome?', 'Rome'], ['and in Rome', 'Rome'], ['а что насчёт Новой Зеландии?', 'Новой Зеландии'], ['а рим', 'рим'],
  ])('another place: %s', (text, name) => {
    expect(plan(text, quakes)).toEqual({ do: 'show', places: [name], topic: 'quakes' });
    expect(plan(text, paris)).toEqual({ do: 'fly', places: [name], topic: null });
    expect(readTalk(text, null)).toBeNull();
  });
  it.each<[string, string]>([
    ['а погода там?', 'weather'], ['какая там погода', 'weather'], ['а пожары?', 'fires'], ['and the weather there?', 'weather'], ['what about fires?', 'fires'], ['ал ауа райы ше?', 'weather'], ['ондағы ауа райы қандай?', 'weather'], ['а теперь ветер', 'wind'],
  ])('another topic: %s', (text, topic) => {
    const t = readTalk(text, paris);
    expect(t).toEqual({ do: 'plan', plan: { do: 'show', places: ['Париж'], topic }, known: paris.places });
  });
  it('a place of an event is a place too, and the whole world is none', () => {
    expect(readTalk('а погода там?', world)).toMatchObject({ plan: { places: ['M 6, Рабаул'], topic: 'weather' }, known: [{ class: 'event' }] });
    expect(plan('а пожары?', world)).toEqual({ do: 'show', places: [], topic: 'fires' });
    expect(plan('а во всём мире?', quakes)).toEqual({ do: 'show', places: [], topic: 'quakes' });
  });
  it.each([
    ['сравни с Лондоном', 'Лондоном'], ['а теперь сравни его с Лондоном', 'Лондоном'], ['compare it with London', 'London'], ['Лондонмен салыстыр', 'Лондон'], ['оны Лондонмен салыстыршы', 'Лондон'],
  ])('a comparison: %s', (text, name) => {
    expect(readTalk(text, quakes)).toEqual({ do: 'plan', plan: { do: 'compare', places: ['Япония', name], topic: 'quakes' }, known: quakes.places });
    expect(readTalk(text, null)).toEqual({ do: 'lost', why: 'withWhat' });
  });
  it.each(['Сравни Алматы и Астану', 'сравни погоду в Риме с Лондоном', 'Compare London and Paris', 'Алматы мен Астананы салыстыр', 'Астананы Алматымен салыстыр'])('names both itself: %s', (text) => expect(readTalk(text, quakes)).toBeNull());
  it.each(['сделай отчёт об этом', 'отчёт', 'report on this', 'make a PDF about it', 'осы туралы есеп жаса'])('a report: %s', (text) => {
    expect(readTalk(text, paris)).toEqual({ do: 'plan', plan: { do: 'report', places: ['Париж'], topic: null }, known: paris.places });
    expect(readTalk(text, null)).toEqual({ do: 'plan', plan: { do: 'report', places: [], topic: null }, known: [] });
  });
  it.each([['добавь Рим', 'Рим'], ['add Rome', 'Rome'], ['Римді қос', 'Римді'], ['и ещё Рим', 'Рим']])('one more: %s', (text, name) => {
    expect(readTalk(text, paris)).toEqual({ do: 'plan', plan: { do: 'tour', places: ['Париж', name], topic: null }, known: paris.places });
    expect(plan(text, versus)).toMatchObject({ do: 'compare', places: ['Алматы', 'Астана', name] });
    expect(plan(text, road)).toMatchObject({ do: 'route', places: ['Алматы', 'Астана', name] });
  });
  it('one end of a way or of a comparison is changed', () => {
    expect(plan('а в Шымкент?', road)).toMatchObject({ do: 'route', places: ['Алматы', 'Шымкент'] });
    expect(plan('а из Шымкента?', road)).toMatchObject({ do: 'route', places: ['Шымкента', 'Астана'] });
    expect(plan('а Рим?', versus)).toMatchObject({ do: 'compare', places: ['Алматы', 'Рим'] });
  });
  it.each([
    ['ещё раз', 'again'], ['повтори, пожалуйста', 'again'], ['once more', 'again'], ['тағы бір рет', 'again'], ['қайталашы', 'again'], ['следующий', 'next'], ['покажи следующее место', 'next'], ['next one', 'next'], ['келесі', 'next'],
    ['предыдущий', 'back'], ['вернись', 'back'], ['go back', 'back'], ['алдыңғы', 'back'], ['продолжай', 'on'], ['давай дальше', 'on'], ['continue', 'on'], ['жалғастыр', 'on'],
  ])('the show itself: %s', (text, what) => expect(readTalk(text, paris)).toEqual({ do: what }));
  it('says so when there is nothing to go on from', () => {
    for (const text of ['а погода там?', 'какая там погода', 'лети туда', 'what is the weather there?', 'сол жердегі ауа райы']) expect(readTalk(text, null), text).toEqual({ do: 'lost', why: 'where' });
  });
  it.each(['а где холоднее?', 'а там опасно?', 'сколько там людей?', 'что взять с собой?', 'is it safe there?', 'ал онда қауіпті ме?', 'спасибо', 'а почему?', 'а расскажи анекдот', 'and why?'])('leaves questions to others: %s', (text) => expect(readTalk(text, paris)).toBeNull());
});

it('takes nothing that says everything itself', () => {
  for (const { text, do: what } of requests as { text: string; do: string; lang: Language }[])
    for (const last of [null, paris, quakes, versus, road]) {
      const t = readTalk(text, last);
      // "Report about this place" is of what was shown last.
      if (what === 'report' && t?.do === 'plan' && t.plan.do === 'report') continue;
      expect(t, text).toBeNull();
    }
});
