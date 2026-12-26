import { describe, expect, it, vi } from 'vitest';
import { NAMED, spot } from './names';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const names = (text: string) => spot(text).map((s) => s.name);
describe('names of places in a request', () => {
  it.each([
    ['погода в алматы', ['Алматы']], ['а че там в сеуле', ['Сеул']], ['из Астаны в Нижний Новгород', ['Астана', 'Нижний Новгород']], ['столица Новой Зеландии', ['Новая Зеландия']], ['от Ростова-на-Дону до Сочи', ['Ростов-на-Дону', 'Сочи']],
    ['Чили и Перу', ['Чили', 'Перу']], ['над Каспийским морем', ['Каспийское море']], ['в Южной Корее и в США', ['Южная Корея', 'США']], ['снег в Альпах', ['Альпы']], ['тайфуны возле Мальдив', ['Мальдив']], ['в Нью-Йорке', ['Нью-Йорк']], ['нью йорк', ['Нью-Йорк']],
    ['Алматыдан Астанаға', ['Алматы', 'Астана']], ['алматыга', ['Алматы']], ['шымкентте', ['Шымкент']], ['Каспий теңізінде', ['Каспий теңізі']], ['Оңтүстік Кореяның', ['Оңтүстік Корея']], ['Мәскеуге', ['Мәскеу']], ['Қарағандының ауасы', ['Қарағанды']], ['Өскеменнен Семейге', ['Өскемен', 'Семей']], ['Парижді', ['Париж']],
    ["Tokyo's weather", ['Tokyo']], ['wind over the north sea', ['North Sea']], ['from new york to los angeles', ['New York', 'Los Angeles']], ['Bosnia and Herzegovina', ['Bosnia and Herzegovina']],
    ['того не надо', []], ['мали ли что', []], ['a nice view', []], ['Fly to Nice', ['Nice']], ['он орал', []], ['в мире', []], ['ночью и днём', []], ['show us', []], ['split it', []],
  ])('%s', (text, want) => expect(names(text)).toEqual(want));

  it('tells where from and where to', () => {
    expect(spot('Таразға Алматыдан').map((s) => s.role)).toEqual(['to', 'from']);
    expect(spot('в Казань из Самары').map((s) => s.role)).toEqual([null, 'from']);
    expect(spot('Астананы Алматымен').map((s) => s.role)).toEqual([null, 'with']);
  });
  it('stand on the planet', () => {
    for (const { at, bounds, names } of NAMED) {
      if (at) expect(Math.abs(at[0]) <= 180 && Math.abs(at[1]) <= 90, names.en[0]).toBe(true);
      if (bounds) expect(bounds[1] < bounds[3] && Math.abs(bounds[0]) <= 180 && Math.abs(bounds[2]) <= 180, names.en[0]).toBe(true);
    }
  });
});
