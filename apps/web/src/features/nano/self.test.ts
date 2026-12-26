import { beforeEach, describe, expect, it } from 'vitest';
import { callOwn, spot } from './names';
import { ordersOf } from './self-parts';
import { knowCommands, lookOf, readSelfAsk } from './self-read';

const HOME = { name: 'Дом', at: [71.4, 51.1] as [number, number] };
const STORE = { name: 'Склад', at: [71.5, 51.2] as [number, number] };
const DACHA = { name: 'Дача', at: [71.6, 51.3] as [number, number] };
beforeEach(() => (callOwn([]), knowCommands([])));

describe('memory', () => {
  it.each([
    ['запомни это место как Дом', 'Дом', null], ['Запомни это место как дом', 'Дом', null], ['сохрани эту точку как мой офис', 'Офис', null], ['запомни Абая 10 как склад', 'Склад', 'Абая 10'],
    ['remember this place as home', 'Home', null], ['save this as my office', 'Office', null], ['осы жерді үй деп есте сақта', 'Үй', null], ['бұл жерді қойма ретінде сақта', 'Қойма', null], ['мой дом — Абая 10', 'Дом', 'Абая 10'], ['назови это место Дача', 'Дача', null],
  ])('%s', (text, name, what) => expect(readSelfAsk(text)).toEqual({ do: 'keep', name, what }));
  it.each(['сохрани это как pdf', 'запомни команду', 'save the table as csv', 'сохрани видео как файл', 'мой дом далеко от Рима?'])('not a place: %s', (t) => expect(readSelfAsk(t)?.do).not.toBe('keep'));
  it('is forgotten by name', () => {
    callOwn([HOME, DACHA]);
    expect(readSelfAsk('забудь дом')).toEqual({ do: 'forget', name: 'Дом' });
    expect(readSelfAsk('forget home')).toEqual({ do: 'forget', name: 'Дом' });
    expect(readSelfAsk('удали место Дача')).toEqual({ do: 'forget', name: 'Дача' });
    expect(readSelfAsk('забудь про Париж')).toBeNull();
    expect(readSelfAsk('үйді ұмыт')).toEqual({ do: 'forget', name: 'Дом' });
  });
});

describe('names of the user', () => {
  it.each([
    ['маршрут домой', 'Дом'], ['погода дома', 'Дом'], ['от дома до склада', 'Дом,Склад'], ['маршрут от склада до Астаны', 'Склад,Астана'], ['үйге дейін жол', 'Дом'], ['take me home', 'Дом'], ['кафе рядом с моим домом', 'Дом'],
    ['route from the warehouse to home', 'Склад,Дом'], ['лети на дачу', 'Дача'], ['Дача', 'Дача'], ['қоймадан үйге', 'Склад,Дом'], ['дачаға ұш', 'Дача'],
  ])('%s', (text, names) => {
    callOwn([HOME, STORE, DACHA]);
    expect(spot(text).map((p) => p.name).join()).toBe(names);
  });
  it.each(['сколько домов в Алматы', 'высокие дома Дубая', 'где работают вулканы', 'покажи дома'])('a plain word: %s', (text) => {
    callOwn([HOME, STORE, DACHA]);
    expect(spot(text).some((p) => p.of.own)).toBe(false);
  });
  it('does not hide a city that everybody knows', () => {
    callOwn([{ name: 'Алматы', at: [1, 1] }]);
    expect(spot('лети в Алматы')[0]?.of.own).toBeUndefined();
  });
  it('the way home', () => {
    expect(readSelfAsk('маршрут домой')).toEqual({ do: 'nowhere', role: 'home' });
    expect(readSelfAsk('погода дома')).toEqual({ do: 'nowhere', role: 'home' });
    callOwn([HOME, STORE]);
    expect(readSelfAsk('маршрут домой')).toEqual({ do: 'way', to: 'Дом' });
    expect(readSelfAsk('как доехать до склада')).toEqual({ do: 'way', to: 'Склад' });
    expect(readSelfAsk('take me home')).toEqual({ do: 'way', to: 'Дом' });
    expect(readSelfAsk('үйге жол көрсет')).toEqual({ do: 'way', to: 'Дом' });
    // Two ends are for the roads.
    expect(readSelfAsk('маршрут от дома до склада')).toBeNull();
    expect(readSelfAsk('маршрут домой через Астану')).toBeNull();
    expect(readSelfAsk('погода дома')).toBeNull();
  });
});

describe('switches', () => {
  it.each([
    ['включи аэропорты', ['+аэропорты']], ['выключи облака', ['-облака']], ['включи аэропорты и порты, выключи облака', ['+аэропорты', '+порты', '-облака']], ['убери все слои', ['-все']],
    ['әуежайларды қос', ['+әуежайларды']], ['әуежайлар мен порттарды қос', ['+әуежайлар', '+порттарды']], ['turn on the airports', ['+the airports']], ['turn clouds off', ['-clouds']], ['включи слой ледники', ['+ледники']], ['светлая тема', ['+светлая тема']], ['на казахском', ['+на казахском']],
  ])('%s', (text, list) => {
    const a = readSelfAsk(text);
    expect(a?.do === 'switch' && a.list.map((x) => (x.on ? '+' : '-') + x.what)).toEqual(list);
  });
  it.each(['включи ветер над Аргентиной', 'Лондондағы камераларды қосшы', 'расскажи на казахском о Риме', 'темная сторона Луны', 'покажи ночные огни', 'спутник', 'русский', 'light', 'добавь Куско', 'убери их'])('not a switch: %s', (t) => expect(readSelfAsk(t)).toBeNull());
  it('looks and languages', () => {
    expect(lookOf('светлая тема')).toEqual({ style: 'light' });
    expect(lookOf('переключи на тёмную тему')).toEqual({ style: 'midnight' });
    expect(lookOf('спутниковый вид')).toEqual({ style: 'satellite' });
    expect(lookOf('dark mode')).toEqual({ style: 'midnight' });
    expect(lookOf('қараңғы тақырып')).toEqual({ style: 'midnight' });
    expect(lookOf('қазақша')).toEqual({ language: 'kk' });
    expect(lookOf('switch to english')).toEqual({ language: 'en' });
    expect(lookOf('переключи язык на русский')).toEqual({ language: 'ru' });
  });
});

describe('several orders', () => {
  it.each([
    ['включи аэропорты, светлая тема и лети в Астану', ['включи аэропорты', 'светлая тема', 'лети в Астану']],
    ['покажи Осаку, потом сделай отчёт и включи тёмную тему', ['покажи Осаку', 'сделай отчёт — Осака', 'включи тёмную тему']],
    ['show Rome, then compare Rome and Athens, then make a report on Athens', ['show Rome', 'compare Rome and Athens', 'make a report on Athens']],
    ['Астананы көрсетіп, содан кейін есеп жаса, әуежайларды қос', ['Астананы көрсет', 'есеп жаса — Астана', 'әуежайларды қос']],
  ])('%s', (text, list) => expect(readSelfAsk(text)).toEqual({ do: 'many', list }));
  it('never more than four', () => expect(ordersOf('покажи Рим; покажи Париж; покажи Осло; покажи Берн; покажи Вену')).toHaveLength(4));
  it.each(['покажи Прагу, а потом Вену', 'покажи Осаку и сделай отчёт', 'погода в Осло и Бергене', 'сначала заеду в банк, потом в аптеку', 'найди банк, найди аптеку и построй маршрут'])('one request: %s', (t) => expect(ordersOf(t)).toBeNull());
});

describe('about the answer', () => {
  it.each(['почему такой ответ', 'откуда данные?', 'Откуда эти цифры?', 'как ты это посчитал?', 'why this answer?', 'how did you calculate this', 'неге бұлай?', 'where does this data come from'])('%s', (t) => expect(readSelfAsk(t)).toEqual({ do: 'why' }));
  it.each(['почему небо голубое', 'почему Рим столица', 'откуда ветер', 'why is the sky blue', 'откуда взялся Байкал'])('a question of its own: %s', (t) => expect(readSelfAsk(t)).toBeNull());
  it.each(['отмени', 'отмени последнее действие', 'верни как было', 'undo', 'undo that', 'болдырма', 'соңғы әрекетті қайтар'])('%s', (t) => expect(readSelfAsk(t)).toEqual({ do: 'undo' }));
});

describe('commands of the organization', () => {
  it('an area to keep may be named', () => {
    expect(readSelfAsk('скачай Алматы для работы без связи')).toEqual({ do: 'offline', place: 'Алматы' });
    expect(readSelfAsk('download Astana for offline use')).toEqual({ do: 'offline', place: 'Astana' });
    expect(readSelfAsk('Алматы картасын офлайн жүктеп ал')).toEqual({ do: 'offline', place: 'Алматы' });
    expect(readSelfAsk('скачай эту область без связи')).toEqual({ do: 'offline' });
    expect(readSelfAsk('скачай карту')).toEqual({ do: 'offline' });
    expect(readSelfAsk('скачай отчёт')).toBeNull();
  });
  it('are run by name and taught in words', () => {
    knowCommands(['Утренний обход']);
    expect(readSelfAsk('утренний обход')).toEqual({ do: 'command', name: 'Утренний обход' });
    expect(readSelfAsk('запусти утренний обход')).toEqual({ do: 'command', name: 'Утренний обход' });
    expect(readSelfAsk('выполни команду «Утренний обход»')).toEqual({ do: 'command', name: 'Утренний обход' });
    expect(readSelfAsk('вечерний обход')).toBeNull();
    expect(readSelfAsk('запомни команду «Обход»: погода в Астане; пожары рядом')).toEqual({ do: 'teach', name: 'Обход', list: ['погода в Астане', 'пожары рядом'] });
  });
});
