import { describe, expect, it } from 'vitest';
import { understandTable } from './own-table';
import { chosenOf, readSheetAsk, type SheetAsk } from './sheet-words';

const table = understandTable({ rows: [['Название', 'Выручка'], ['Филиал Север', 5], ['Филиал Юг', 7]], comma: 'decimal', skipped: 0 });
const read = (text: string, open = true) => readSheetAsk(text, { table: open ? table : null, before: false, names: (w) => /^(?:филиал север|дом)$/i.test(w) });
const all: [string, SheetAsk][] = [
  ['Проверь таблицу', { do: 'check', of: 'all' }],
  ['Найди ошибки в файле', { do: 'check', of: 'all' }],
  ['Кестені тексер', { do: 'check', of: 'all' }],
  ['Check my table', { do: 'check', of: 'all' }],
  ['Есть ли дубли?', { do: 'check', of: 'twins' }],
  ['Қайталанатын жолдарды көрсет', { do: 'check', of: 'twins' }],
  ['Find duplicates', { do: 'check', of: 'twins' }],
  ['Покажи пустые ячейки', { do: 'check', of: 'blank' }],
  ['Какие точки не в той стране?', { do: 'check', of: 'outside' }],
  ['Соедини две таблицы по коду', { do: 'join', by: 'коду' }],
  ['Объедини таблицы', { do: 'join', by: null }],
  ['Кестелерді код бойынша біріктір', { do: 'join', by: 'код' }],
  ['Join the tables by code', { do: 'join', by: 'code' }],
  ['Сравни две версии таблицы', { do: 'diff', by: null }],
  ['Что изменилось в таблице?', { do: 'diff', by: null }],
  ['Кестеде не өзгерді?', { do: 'diff', by: null }],
  ['Compare the two versions', { do: 'diff', by: null }],
  ['Верни исходную таблицу', { do: 'back' }],
  ['Найди адреса на карте', { do: 'locate' }],
  ['Мекенжайларды картадан тап', { do: 'locate' }],
  ['Put the addresses on the map', { do: 'locate' }],
  ['Где сделано это фото?', { do: 'photo' }],
  ['Сурет қайда түсірілген?', { do: 'photo' }],
  ['Where was this photo taken?', { do: 'photo' }],
  ['Найди адреса в письме', { do: 'letter' }],
  ['Addresses from the letter', { do: 'letter' }],
  ['Добавь точку «Склад» здесь', { do: 'add', name: 'Склад', where: null }],
  ['Добавь точку Склад в Алматы', { do: 'add', name: 'Склад', where: 'Алматы' }],
  ['Добавь точку Склад 2, Алматы, Абая 10', { do: 'add', name: 'Склад 2', where: 'Алматы, Абая 10' }],
  ['Add a point "Depot" at 10 Abay Avenue, Almaty', { do: 'add', name: 'Depot', where: '10 Abay Avenue, Almaty' }],
  ['«Қойма» нүктесін қос', { do: 'add', name: 'Қойма', where: null }],
  ['Переименуй Филиал Север в Филиал Запад', { do: 'rename', from: 'Филиал Север', to: 'Филиал Запад' }],
  ['Rename "A" to "B"', { do: 'rename', from: 'A', to: 'B' }],
  ['«Дом» атауын «Үй» деп өзгерт', { do: 'rename', from: 'Дом', to: 'Үй' }],
  ['Удали точку Склад', { do: 'remove', name: 'Склад' }],
  ['Удали дом', { do: 'remove', name: 'дом' }],
  ['«Қойма» нүктесін өшір', { do: 'remove', name: 'Қойма' }],
  ['Delete the point Depot', { do: 'remove', name: 'Depot' }],
  ['Прикрепи документ к точке Склад', { do: 'attach', to: 'Склад' }],
  ['Прикрепи договор к этому месту', { do: 'attach', to: null }],
  ['Attach a document to Depot', { do: 'attach', to: 'Depot' }],
  ['Найди в документах аренду', { do: 'search', words: 'аренду' }],
  ['Что в документах написано про срок оплаты?', { do: 'search', words: 'срок оплаты' }],
  ['Құжаттардан жалға алу ізде', { do: 'search', words: 'жалға алу' }],
  ['Search my documents for rent', { do: 'search', words: 'rent' }],
  ['Покажи мои документы', { do: 'docs' }],
];
describe('requests to the files of the user', () => {
  it.each(all)('%s', (text, want) => expect(read(text)).toEqual(want));
  it('leaves to others what is theirs', () => {
    for (const t of ['Удали слой погоды', 'Убери маршрут', 'Удали историю', 'Убери всё', 'Добавь остановку в Караганде', 'Сравни Алматы и Астану', 'Сравни погоду в двух городах', 'Проверь погоду в Астане', 'Найди аптеку', 'Remove the layer', 'Delete the watch', 'Покажи пожары', 'Маршрутты өшір', 'Назови столицу Франции', 'Найди адрес Абая 10', 'Где Париж?', 'Добавь слой ветра', 'Проверь мой участок', 'Где это снято?', 'Что нового?', 'Что изменилось за неделю?', 'Запомни это место как дача', 'Проверь поставщика'])
      expect([t, read(t)]).toEqual([t, null]);
    expect(read('Есть ли дубли?', false)).toBeNull();
  });
  it('one name is not the other', () => {
    const list = ['Склад 1', 'Склад 12', 'Филиал Север', 'Филиал Северный'];
    expect(chosenOf('Склад 1', list, String)).toEqual(['Склад 1']);
    expect(chosenOf('склад', list, String)).toEqual([]);
    expect(chosenOf('Север', ['Филиал Север', 'Филиал Юг'], String)).toEqual(['Филиал Север']);
  });
});
