import { expect, it, vi } from 'vitest';
import { known } from './facts';
import { namedAs } from './names';
import { guess } from './plan';
import { regionAt } from './regions';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

it('knows parts of the world in three languages and with endings', () => {
  const names = [
    'Сибирь', 'Сибири', 'Альпы', 'в Альпах', 'Калифорния', 'Европа', 'Каспийское море', 'Анды', 'Андах', 'Бавария', 'Баварии', 'Тоскана', 'Тоскане', 'Каталония', 'Онтарио', 'Небраска', 'Бенгальский залив', 'Бенгальском заливе', 'Гудзонов залив', 'Мексиканский залив',
    'Скандинавия', 'Пиренеи', 'Карпаты', 'Аппалачи', 'Апеннины', 'Прованс', 'Хоккайдо', 'Патагония', 'Берингов пролив', 'Ла-Манш', 'Гренландия', 'Устюрт',
    'Bavaria', 'Tuscany', 'Andes', 'the Andes', 'Gulf of Mexico', 'Great Plains', 'Hudson Bay', 'Scandinavia', 'Siberia', 'Alps', 'California', 'Europe', 'Caspian Sea', 'Carpathians',
    'Сібір', 'Альпі', 'Еуропа', 'Каспий теңізі', 'Бавария', 'Анд таулары',
  ].map((n) => n.replace(/^в /, ''));
  expect(names.filter((n) => !known(n, 'ru') && !regionAt(n, 'ru') && !(namedAs(n)?.bounds))).toEqual([]);
});
it('frames every part of the world', () => {
  const p = regionAt('Анды', 'en')!;
  expect(p.name).toMatch(/Andes/);
  expect(p.bounds![1]).toBeLessThan(-45);
  expect(p.bounds![3]).toBeGreaterThan(5);
});
it('does not take a town or a country for a part of the world', () => {
  for (const n of ['Алматы', 'Париж', 'Талдыкорган', 'аптека', 'Байтерек', 'Медеу', 'Рахат', 'Магнум']) expect(regionAt(n, 'ru'), n).toBeNull();
});
it('is asked for by name alone', () => {
  for (const n of ['покажи Анды', 'лети в Баварию', 'show the Andes']) expect(guess(n)?.places.length, n).toBe(1);
});
