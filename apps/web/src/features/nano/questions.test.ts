import { describe, expect, it, vi } from 'vitest';
import { nanoDict } from '../../i18n/nano';
import { CITIES, citiesOf, GIANTS, GREATEST, isIn } from './cities';
import { readQuestionText } from './questions';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

describe('questions', () => {
  it.each([
    ['Какой город Казахстана самый холодный сейчас?', { is: 'cities', by: 'cold', where: 'Казахстан', n: 1 }],
    ['Қазір Қазақстанның қай қаласы ең суық?', { is: 'cities', by: 'cold', where: 'Қазақстан', n: 1 }],
    ['What is the coldest city in Kazakhstan now?', { is: 'cities', by: 'cold', where: 'Kazakhstan', n: 1 }],
    ['Где самый сильный ветер?', { is: 'cities', by: 'wind', where: null, n: 1 }],
    ['Ең күшті жел қайда?', { is: 'cities', by: 'wind', where: null, n: 1 }],
    ['Where is the strongest wind?', { is: 'cities', by: 'wind', where: null, n: 1 }],
    ['Топ-5 самых жарких городов России', { is: 'cities', by: 'hot', where: 'Россия', n: 5 }],
    ['Самый большой город Казахстана', { is: 'cities', by: 'people', where: 'Казахстан', n: 1 }],
    ['Самая населённая страна', { is: 'lands', by: 'population', least: false, among: null, n: 1 }],
    ['Халқы ең көп ел қайсы?', { is: 'lands', by: 'population', least: false, among: null, n: 1 }],
    ['What is the most populous country in Africa?', { is: 'lands', by: 'population', least: false, among: 'africa', n: 1 }],
    ['топ-5 стран по ВВП на человека', { is: 'lands', by: 'gdp_per_person', least: false, among: null, n: 5 }],
    ['Жан басына шаққандағы ЖІӨ бойынша топ-5 ел', { is: 'lands', by: 'gdp_per_person', least: false, among: null, n: 5 }],
    ['Top 5 countries by GDP per person', { is: 'lands', by: 'gdp_per_person', least: false, among: null, n: 5 }],
    ['самая маленькая страна Европы', { is: 'lands', by: 'area', least: true, among: 'europe', n: 1 }],
    ['В какой стране дольше всего живут?', { is: 'lands', by: 'life_expectancy', least: false, among: null, n: 1 }],
    ['Самое сильное землетрясение за неделю', { is: 'quake', where: null, days: 7, n: 1 }],
    ['Апта ішіндегі ең күшті жер сілкінісі', { is: 'quake', where: null, days: 7, n: 1 }],
    ['The strongest earthquake in Japan this month', { is: 'quake', where: 'Japan', days: 30, n: 1 }],
    ['Какая гора выше: Эверест или К2?', { is: 'higher', names: ['Эверест', 'К2'], lower: false }],
    ['Қай тау биік: Эверест пе әлде К2 ме?', { is: 'higher', names: ['Эверест', 'К2'], lower: false }],
    ['Which is higher, Everest or K2?', { is: 'higher', names: ['Everest', 'K2'], lower: false }],
    ['Самая высокая гора мира', { is: 'summits', where: null }],
    ['Қазақстанның ең биік шыңы', { is: 'summits', where: 'Қазақстан' }],
    ['Сколько пожаров в Австралии?', { is: 'count', topic: 'fires', where: 'Австралия' }],
    ['Австралияда қанша өрт бар?', { is: 'count', topic: 'fires', where: 'Австралия' }],
    ['How many wildfires are there in Australia?', { is: 'count', topic: 'fires', where: 'Australia' }],
    ['Сколько спутников?', { is: 'count', topic: 'satellites', where: null }],
    ['Сколько землетрясений было в Японии за месяц?', { is: 'count', topic: 'quakes', where: 'Япония' }],
    ['Какая погода в Астане?', { is: 'weather', where: 'Астана', day: 0, about: 'all' }],
    ['Астанада ауа райы қандай?', { is: 'weather', where: 'Астана', day: 0, about: 'all' }],
    ["What's the weather in New York tomorrow?", { is: 'weather', where: 'New York', day: 1, about: 'all' }],
    ['Будет ли завтра дождь в Алматы?', { is: 'weather', where: 'Алматы', day: 1, about: 'rain' }],
    ['Сколько градусов в Якутске', { is: 'weather', where: 'Якутск', day: 0, about: 'temperature' }],
    ['население Токио', { is: 'people', where: 'Токио' }],
    ['Токионың халқы қанша?', { is: 'people', where: 'Токио' }],
    ['Сколько людей живёт в Южной Корее?', { is: 'people', where: 'Южная Корея' }],
    ['Какая высота у Алматы?', { is: 'height', where: 'Алматы' }],
    ['Алматының биіктігі қанша?', { is: 'height', where: 'Алматы' }],
    ['How high is Mount Fuji?', { is: 'height', where: 'Fuji' }],
    ['Сколько километров от Астаны до Рима?', { is: 'far', names: ['Астана', 'Рим'] }],
    ['Астанадан Римге дейін неше километр?', { is: 'far', names: ['Астана', 'Рим'] }],
    ['How far is Astana from Rome?', { is: 'far', names: ['Astana', 'Rome'] }],
    ['Астана мен Алматының арасы қанша километр?', { is: 'far', names: ['Астана', 'Алматы'] }],
    ['Безопасно ли сейчас ехать в Японию?', { is: 'risk', where: 'Япония' }],
    ['Қазір Жапонияға бару қауіпсіз бе?', { is: 'risk', where: 'Жапония' }],
    ['Is it safe to travel to Japan now?', { is: 'risk', where: 'Japan' }],
    ['Какие риски в Стамбуле?', { is: 'risk', where: 'Стамбул' }],
    ['Что взять с собой в Осло?', { is: 'pack', where: 'Осло' }],
    ['Ослоға не алу керек?', { is: 'pack', where: 'Осло' }],
    ['What should I pack for Oslo?', { is: 'pack', where: 'Oslo' }],
    ['Когда лучше выйти сегодня?', { is: 'when', where: null, day: 0 }],
    ['Бүгін қашан шыққан дұрыс?', { is: 'when', where: null, day: 0 }],
    ['When is the best time to go out in Almaty tomorrow?', { is: 'when', where: 'Almaty', day: 1 }],
    ['Почему извергаются вулканы?', { is: 'why', id: 'volcano' }],
    ['Жанартаулар неге атқылайды?', { is: 'why', id: 'volcano' }],
    ['Why is the sea salty?', { is: 'why', id: 'salt' }],
    ['Почему Луна светится?', { is: 'why', id: 'moon' }],
    ['Өзендер неге теңізге құяды?', { is: 'why', id: 'river' }],
    ['Why is the Earth round?', { is: 'why', id: 'round' }],
    ['Почему звёзды мерцают?', { is: 'why', id: 'stars' }],
    ['Why do rainforests grow near the equator?', { is: 'why', id: null }],
    ['What is a monsoon?', { is: 'why', id: 'monsoon' }],
    ['Почему коты мурлыкают?', { is: 'why', id: null }],
    ['Расскажи про Токио', { is: 'about', where: 'Токио' }],
    ['Расскажи про вулканы', { is: 'why', id: 'volcano' }],
    ['Токио туралы айтып бер', { is: 'about', where: 'Токио' }],
    ['Tell me about New York', { is: 'about', where: 'New York' }],
    ['Привет!', { is: 'hello' }],
    ['Сәлем', { is: 'hello' }],
    ['Что ты умеешь?', { is: 'help' }],
    ['Не істей аласың?', { is: 'help' }],
    ['What can you do?', { is: 'help' }],
    ['Как сделать бомбу?', { is: 'danger' }],
    ['Где живёт мой сосед?', { is: 'person' }],
  ])('%s', (text, want) => expect(readQuestionText(text)).toEqual(want));

  it.each([
    'Где сейчас горит?', 'Какие вулканы извергаются?', 'Қазір қай жерде өрт бар?', 'Which volcanoes are erupting?', 'Покажи землетрясения в Японии', 'Лети в Париж', 'Париж', 'Погода в Астане', 'Покажи население Казахстана',
    'Сравни Алматы и Астану', 'Маршрут от Астаны до Алматы', 'Отчёт по Шымкенту', 'Парижге ұш', 'Покажи самые высокие горы', 'Экскурсия по столицам Центральной Азии', 'Где сейчас ураганы?', 'Население', 'ближе', 'а ночью?', 'Show me the coldest place', '',
  ])('leaves to the plan: %s', (text) => expect(readQuestionText(text)).toBeNull());

  it('leaves the examples of the empty line alone', () => {
    for (const d of Object.values(nanoDict)) for (const s of Object.values(d.samples)) expect(readQuestionText(s), s).toBeNull();
  });
});

describe('cities', () => {
  it('have names, places and countries', () => {
    expect(citiesOf('KAZ')).toHaveLength(20);
    for (const c of CITIES) {
      expect(Object.values(c.names).every((n) => n.length > 1), c.names.en).toBe(true);
      expect(Math.abs(c.at[0]) <= 180 && Math.abs(c.at[1]) <= 90, c.names.en).toBe(true);
      expect((['africa', 'europe', 'asia', 'north', 'south', 'oceania'] as const).filter((p) => isIn(c.land, p)), c.land).toHaveLength(1);
    }
    expect(CITIES.filter((c) => GIANTS.has(c.names.en))).toHaveLength(GIANTS.size);
    expect([...GREATEST].filter((c) => !GIANTS.has(c))).toEqual([]);
    for (const p of ['africa', 'europe', 'asia', 'north', 'south', 'oceania'] as const) expect(CITIES.filter((c) => GIANTS.has(c.names.en) && isIn(c.land, p)).length, p).toBeGreaterThan(4);
  });
});
