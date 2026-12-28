import { describe, expect, it, vi } from 'vitest';
import { doubtIn } from './doubt';
import exam from './exam.json';
import { twoOf, wanted } from './meant';
import practice from './practice.json';
import requests from './requests.json';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('what is not wanted is left out', () => {
  it.each([
    ['не показывай облака, покажи дождь в Лионе', 'покажи дождь в Лионе'], ['не Москву, а Казань', 'Казань'], ['покажи Рим, а не Париж', 'покажи Рим'], ['лети в Осло вместо Бергена', 'лети в Осло'], ['покажи Токио без облаков', 'покажи Токио'],
    ['Мәскеуді емес, Ташкентті көрсет', 'Ташкентті көрсет'], ['forget Paris, take me to Nice', 'take me to Nice'], ['hide the clouds and show me fires in Spain', 'show me fires in Spain'], ['Dublin instead of London', 'Dublin'],
  ])('%s', (text, want) => expect(wanted(text)).toBe(want));
  it.each(['не опасно ли сейчас в Израиле', 'не подскажешь, где Перу?', 'то же самое без Рима', 'Нет ли пожаров в Греции?', 'покажи дождь', 'isn’t it cold in Oslo?', 'Нидерланды', 'Небраска и Невада'])('stays: %s', (text) => expect(wanted(text)).toBe(text));
});

describe('two requests in one', () => {
  it.each([
    ['покажи Осаку и сделай по ней отчёт', 'покажи Осаку', 'сделай по ней отчёт'], ['погода в Ереване и маршрут туда из Тбилиси', 'погода в Ереване', 'маршрут туда из Тбилиси'], ['show me Rome and then compare it with Athens', 'show me Rome', 'compare it with Athens'],
    ['Токионы көрсет, содан кейін сол туралы есеп жаса', 'Токионы көрсет', 'сол туралы есеп жаса'], ['Дубайдың ауа райы мен әуежайлары', 'Дубайдың ауа райы', 'әуежайлары — Дубай'],
  ])('%s', (text, first, next) => expect(twoOf(text)).toEqual({ first, next }));
  it.each(['покажи Прагу, а потом Вену', 'Рим и Афины покажи', 'Алматы мен Астананы салыстыр', 'погода в Осло и Бергене', 'Алматы, Астана және Шымкентті көрсет', 'Bosnia and Herzegovina', 'compare the weather in Oslo and Rome', 'маршрут из Осло и до Бергена'])('one: %s', (text) => expect(twoOf(text)).toBeNull());
});

describe('a doubt', () => {
  const rows = (text: string, lang: 'ru' | 'kk' | 'en' = 'ru') => {
    const d = doubtIn(text, lang);
    return d && ('rows' in d ? d.rows.map((r) => `${r.name}, ${r.value}`) : d.chosen.place?.at ?? d.chosen.name);
  };
  it('is asked about when a name is of several places', () => {
    expect(rows('show me Georgia', 'en')).toEqual(['Georgia, country, Caucasus', 'Georgia, state, USA']);
    expect(rows('weather in St Petersburg', 'en')).toEqual(['Saint Petersburg, city, Russia', 'St. Petersburg, city, Florida, USA']);
    expect(rows('Павлодар')).toEqual(['Павлодар, город', 'Павлодарская область, область']);
    expect(rows('Семей', 'kk')).toEqual(['Семей, қала', 'Абай облысы, облыс']);
    expect(rows('погода в Гранаде')).toHaveLength(2);
    expect(rows('покажи Балхаш')).toHaveLength(2);
    expect(rows('погода в Конго')).toHaveLength(2);
  });
  it('is asked about when it is not clear what to do with two places', () => {
    expect(rows('Алматы Астана')).toEqual(['Маршрут, на машине', 'Сравнить, рядом, в цифрах', 'Показать оба места, одно за другим']);
    expect(rows('oslo - bergen', 'en')).toHaveLength(3);
  });
  it('is cleared by another word', () => {
    expect(rows('Georgia, the US state', 'en')).toEqual([-83.4, 32.7]);
    expect(rows('Гранада в Испании')).toEqual([-3.6, 37.18]);
    expect(rows('озеро Балхаш')).toBeNull();
    expect(rows('покажи город Балхаш')).toEqual([74.98, 46.85]);
  });
  it.each(['Корея', 'Грузия', 'Санкт-Петербург', 'Лондон', 'Париж', 'лети в Павлодар', 'погода в Павлодаре', 'Павлодарская область', 'погода в Балхаше', 'Алматы', 'Астана', 'Алжир', 'Мексика', 'Осло, Берген', 'Сравни Алматы и Астану', 'маршрут Алматы Астана'])('is not there: %s', (text) => expect(rows(text)).toBeNull());
  it('does not bother: of ordinary requests less than 3 % are asked about', () => {
    const all = [...requests, ...exam, ...practice];
    const asked = all.filter((r) => { const d = doubtIn(twoOf(wanted(r.text))?.first ?? wanted(r.text), r.lang as 'ru'); return d && 'rows' in d; });
    // Each of these has two places that it may mean.
    expect(asked.map((r) => r.text)).toEqual(['tell me something about Georgia', 'маган балхашты корсетши', 'Байқоңырға апар', 'Конгодағы вулкандарды көрсетші']);
  });
});
