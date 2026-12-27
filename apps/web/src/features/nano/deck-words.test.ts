import { describe, expect, it, vi } from 'vitest';
import { type DeckAsk, readDeckAsk } from './deck-words';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));
const read = (text: string, file = false, last: string | null = null) => readDeckAsk(text, { file, last });
const all: [string, DeckAsk][] = [
  ['Сделай презентацию в PowerPoint о Казахстане', { do: 'slides', about: 'Казахстан', file: false }],
  ['Подготовь доклад о Японии', { do: 'slides', about: 'Япония', file: false }],
  ['Жапония туралы баяндама жаса', { do: 'slides', about: 'Жапония', file: false }],
  ['Make a PowerPoint about Japan', { do: 'slides', about: 'Japan', file: false }],
  ['Сделай PowerPoint по моей таблице', { do: 'slides', about: null, file: true }],
  ['Отчёт по всем филиалам', { do: 'branches' }],
  ['Барлық филиал бойынша есеп', { do: 'branches' }],
  ['Report on all branches', { do: 'branches' }],
  ['Присылай отчёт на почту каждый день', { do: 'mail' }],
  ['Күн сайын поштаға есеп жібер', { do: 'mail' }],
  ['Send me a daily report by email', { do: 'mail' }],
  ['Режим витрины', { do: 'showcase' }],
  ['Витрина режимі', { do: 'showcase' }],
  ['Showcase mode', { do: 'showcase' }],
  ['Мой сценарий показа', { do: 'script', play: false }],
  ['Покажи мой сценарий', { do: 'script', play: true }],
  ['Менің сценарийімді көрсет', { do: 'script', play: true }],
  ['Play my script', { do: 'script', play: true }],
  ['Поставь логотип компании в отчёты', { do: 'brand' }],
  ['Компания логотипін қой', { do: 'brand' }],
  ['Company colours in reports', { do: 'brand' }],
  ['Дай код для сайта', { do: 'widget' }],
  ['Вставь карту на мой сайт', { do: 'widget' }],
  ['Сайтқа арналған виджет', { do: 'widget' }],
  ['Embed the map', { do: 'widget' }],
  ['График населения Казахстана', { do: 'chart', rest: 'График населения Казахстана' }],
  ['Қазақстан халқының графигі', { do: 'chart', rest: 'Қазақстан халқының графигі' }],
  ['Chart of inflation in Turkey', { do: 'chart', rest: 'Chart of inflation in Turkey' }],
  ['Экскурсия по Алматы с голосом', { do: 'tour', place: 'Алматы' }],
  ['Проведи экскурсию по городу Астана', { do: 'tour', place: 'Астана' }],
  ['Алматы бойынша экскурсия жүргіз', { do: 'tour', place: 'Алматы' }],
  ['Walking tour of Paris', { do: 'tour', place: 'Paris' }],
  ['Казахстан тогда и сейчас', { do: 'then', place: 'Казахстан' }],
  ['Как изменился Китай с 1990 года?', { do: 'then', place: 'Китай' }],
  ['Қазақстан бұрын және қазір', { do: 'then', place: 'Қазақстан' }],
  ['How has China changed since 1990?', { do: 'then', place: 'China' }],
];
describe('shows and reports', () => {
  it.each(all)('%s', (text, want) => expect(read(text)).toEqual(want));
  it('leaves to others what is theirs', () => {
    for (const t of ['Сделай презентацию о Японии', 'Расскажи о Японии', 'Устрой экскурсию по крупнейшим городам Бразилии', 'Экскурсия по великим вулканам', 'tour of the great volcanoes', 'график работы аптеки', 'Как изменилась погода в Астане?', 'Что изменилось за неделю?', 'Отчёт о Париже', 'Сделай отчёт об этом месте', 'покажи на экране Токио', 'i fancy a tour of the main cities in Morocco', 'write a python script', 'сохрани как видео', 'Is Tunisia safe for tourists?', 'Утренняя сводка', 'Проверь мой участок', 'Где торговая витрина магазина?', 'Во сколько лучше гулять в Самаре?', 'Сравни Алматы и Астану'])
      expect([t, read(t)]).toEqual([t, null]);
  });
  it('"here" is what was shown last', () => {
    expect(read('Как изменилась эта страна?', false, 'Япония')).toEqual({ do: 'then', place: 'Япония' });
    expect(read('Сделай доклад об этом', false, 'Рим')).toEqual({ do: 'slides', about: 'Рим', file: false });
  });
});
