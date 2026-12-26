import type { Language } from '@jafari/maps';
import { plural } from './plural';

const ru = {
  slides: {
    making: (n: number, all: number) => `Слайд ${n} из ${all}`, ready: 'Презентация готова', text: (n: number) => `${plural('ru', n, { one: 'слайд', few: 'слайда', many: 'слайдов', other: 'слайда' })}. Слова, таблицы и полосы можно править в PowerPoint, картой служит снимок.`,
    again: 'Скачать ещё раз', about: 'О чём сделать презентацию?', aboutText: 'Назовите страну или город, например «Сделай PowerPoint о Казахстане», или откройте таблицу.', none: 'Рассказать не о чем', noneText: 'О таком месте на этом сервере нет данных.',
    data: 'Данные', all: 'Все места', top: (c: string) => `Больше всего: ${c}`, sources: 'Источники', made: (s: string) => `Составлено ${s}`, sub: 'Рассказ с картами', own: 'Ваш файл', rows: 'Строк', placed: 'На карте', sum: (c: string) => `Сумма: ${c}`, avg: (c: string) => `Среднее: ${c}`,
  },
  branches: {
    title: (n: number) => `Отчёт по местам: ${n}`, making: (n: number, all: number) => `Готовлю ${n} из ${all}`, ready: 'Отчёт готов', text: (n: number, pictures: number) => `Мест в отчёте: ${n}, со снимком карты: ${pictures}. Для остальных только данные.`,
    whole: 'Все места', need: 'Нет мест для отчёта', needText: 'Откройте таблицу с филиалами или сохраните места в «Моих местах».',
    coords: 'Координаты', address: 'Адрес', weather: 'Погода на 72 часа', near: 'Рядом', calm: 'Опасных событий рядом не нашёл', people: (km: number) => `Людей в радиусе ${km} км`, noWeather: 'прогноза нет', worst: 'Требуют внимания',
    line: (a: string, b: string, wind: string, rain: string) => `от ${a} до ${b} °C, порывы до ${wind} м/с, осадки ${rain} мм`,
    limits: 'События: землетрясения, пожары, ураганы и извержения за последние дни. Если источник молчит, это не значит, что опасности нет. Прогноз и число людей считаны по моделям.', more: (n: number) => `Не вошло мест: ${n}`, rough: 'Место приблизительное',
  },
  chart: {
    what: 'Что нарисовать?', whatText: 'Например: «График населения Казахстана», «График температуры в Астане» или, с открытой таблицей, «График выручки по городам».', none: 'Данных для графика нет', noneText: 'Чтобы не выдумывать линию, график не рисую.',
    years: (a: number, b: number) => `Годы: ${a}–${b}`, last: (at: string, v: string) => `Последнее значение (${at}): ${v}.`, change: (v: string) => `Изменение за весь срок: ${v}.`, forecast: 'Прогноз по часам, это не измерения.', others: (n: number) => `Показаны первые ${n}.`,
    temperature: 'Температура', wind: 'Ветер', gusts: 'Порывы ветра', precipitation: 'Осадки', humidity: 'Влажность', pressure: 'Давление',
  },
  tour: { kind: 'Экскурсия', begin: (n: number, km: string) => `Остановок: ${n}, пешком по прямой ${km}. Начинаем.`, first: 'Первая остановка.', next: (m: string) => `Отсюда ${m} по прямой.`, built: (y: string) => `Год постройки: ${y}.`, architect: (s: string) => `Архитектор: ${s}.`, heritage: 'Охраняется как памятник.', address: (s: string) => `Адрес: ${s}.`, end: (n: number) => `Остановок было: ${n}. Экскурсия окончена.`, none: 'Мало данных для экскурсии', noneText: (s: string) => `${s}: на карте слишком мало мест с названием и описанием. Выдумывать рассказ не буду.`, mute: 'Голоса для этого языка на сервере нет, читайте текст.' },
  then: {
    title: (s: string) => `${s}: тогда и сейчас`, text: (a: number) => `Сравниваю первый и последний год, за которые есть данные, начиная с ${a}.`, none: 'Сравнить не с чем', noneText: (s: string) => `${s}: данные по годам есть только у стран, с 1990 года. Снимков по датам на карте нет.`,
    row: (a: string, y1: number, b: string, y2: number) => `${a} (${y1}) → ${b} (${y2})`, limits: 'Годы у показателей разные: берётся первый и последний, где значение есть.', chart: 'График', quakes: (s: string) => `Землетрясения за месяц: ${s}`, ask: (s: string) => `Землетрясения за месяц ${s}`,
  },
  showcase: { start: 'Режим витрины', text: 'Карта сама показывает города и события. Выход: любое касание или клавиша.', exit: 'Нажмите, чтобы выйти', now: 'Сейчас в мире', city: 'Города мира', day: 'за сутки', noData: 'Свежих событий нет, показываю города' },
  script: {
    title: 'Свой сценарий показа', text: 'Одна строка: место, тире, ваш текст. Строка без места показывает всю планету.', sample: 'Алматы — Здесь наш главный офис\nАстана — Второй филиал открыт весной\n— Мы работаем по всему миру', label: 'Сценарий', play: 'Показать', empty: 'Сценарий пока пуст', emptyText: 'Скажите «Мой сценарий показа» и впишите места и слова.', lost: (s: string) => `Не нашёл: ${s}`, lostText: 'Исправьте название или уберите строку.', kept: 'Сценарий хранится в этом браузере.', order: 'Покажи мой сценарий', many: (n: number) => `Не больше ${n} строк`,
  },
  brand: { title: 'Стиль компании в отчётах', text: 'Логотип, название и цвет встанут в PDF и PowerPoint. Хранятся только в этом браузере.', name: 'Название компании', color: 'Цвет шапки', logo: 'Выбрать логотип', drop: 'Убрать логотип', reset: 'Вернуть обычный вид', bad: 'Этот файл не открывается как картинка', full: 'В браузере не хватает места для логотипа', preview: 'Так выглядит шапка отчёта', page: 'Отчёт' },
  widget: {
    title: 'Карта для вашего сайта', text: 'Вставьте код на страницу. Карта откроется там, где она стоит сейчас.', code: 'Код вставки', copy: 'Скопировать код', copied: 'Код скопирован', size: 'Размер', frame: 'Карта Jafari Maps', sizes: { small: 'Маленькая', wide: 'Во всю ширину', tall: 'Высокая' },
    none: 'Сейчас вставка запрещена всем сайтам.', open: 'Карта покажется только на сайтах, которые разрешил администратор. Он делает это тем же запросом под своим входом.', private: 'Карта на этом сервере открывается только после входа, поэтому на чужом сайте будет просьба войти.', sites: 'Разрешённые сайты', hint: 'По одному в строке, например https://example.kz. Пустой список запрещает всем.', save: 'Сохранить список', saved: 'Список сохранён', bad: (s: string) => `Не похоже на адрес сайта: ${s}`, failed: 'Не удалось сохранить', local: 'Адрес этого сервера виден только в вашей сети. Для сайта в интернете нужен открытый адрес с HTTPS.',
  },
};
export type DeckDict = typeof ru;

const kk: DeckDict = {
  slides: {
    making: (n, all) => `${all} слайдтың ${n}-сі`, ready: 'Таныстырылым дайын', text: (n) => `${n} слайд. Сөздерді, кестелер мен жолақтарды PowerPoint-та өзгертуге болады, карта сурет түрінде.`,
    again: 'Қайта жүктеу', about: 'Не туралы жасайын?', aboutText: 'Ел немесе қала атаңыз, мысалы «Қазақстан туралы PowerPoint жаса», немесе кесте ашыңыз.', none: 'Айтатын ештеңе жоқ', noneText: 'Бұл серверде мұндай жер туралы дерек жоқ.',
    data: 'Деректер', all: 'Барлық орын', top: (c) => `Ең көбі: ${c}`, sources: 'Дереккөздер', made: (s) => `Жасалған күні: ${s}`, sub: 'Карталары бар әңгіме', own: 'Сіздің файлыңыз', rows: 'Жол саны', placed: 'Картада', sum: (c) => `Қосындысы: ${c}`, avg: (c) => `Орташасы: ${c}`,
  },
  branches: {
    title: (n) => `Орындар бойынша есеп: ${n}`, making: (n, all) => `Дайындалуда: ${all} ішінен ${n}`, ready: 'Есеп дайын', text: (n, pictures) => `Есептегі орын: ${n}, карта суретімен: ${pictures}. Қалғандарында тек деректер.`,
    whole: 'Барлық орын', need: 'Есепке орын жоқ', needText: 'Филиалдары бар кестені ашыңыз немесе орындарды «Менің орындарымда» сақтаңыз.',
    coords: 'Координаттар', address: 'Мекенжай', weather: '72 сағаттық ауа райы', near: 'Жақын жерде', calm: 'Жақын жерден қауіпті оқиға таппадым', people: (km) => `${km} км аумақтағы адам саны`, noWeather: 'болжам жоқ', worst: 'Назар аудару керек',
    line: (a, b, wind, rain) => `${a}…${b} °C, желдің екпіні ${wind} м/с дейін, жауын ${rain} мм`,
    limits: 'Оқиғалар: соңғы күндердегі жер сілкіністері, өрттер, дауылдар мен атқылаулар. Дереккөз үнсіз болса, бұл қауіп жоқ деген сөз емес. Болжам мен адам саны модель бойынша есептелген.', more: (n) => `Енбей қалған орын: ${n}`, rough: 'Орны шамамен',
  },
  chart: {
    what: 'Нені сызайын?', whatText: 'Мысалы: «Қазақстан халқының графигі», «Астанадағы температура графигі» немесе ашық кестемен «Қалалар бойынша түсім графигі».', none: 'Графикке дерек жоқ', noneText: 'Сызықты ойдан шығармас үшін график сызбаймын.',
    years: (a, b) => `Жылдар: ${a}–${b}`, last: (at, v) => `Соңғы мәні (${at}): ${v}.`, change: (v) => `Бүкіл кезеңдегі өзгеріс: ${v}.`, forecast: 'Сағаттық болжам, бұл өлшеу емес.', others: (n) => `Алғашқы ${n} көрсетілген.`,
    temperature: 'Температура', wind: 'Жел', gusts: 'Жел екпіні', precipitation: 'Жауын-шашын', humidity: 'Ылғалдылық', pressure: 'Қысым',
  },
  tour: { kind: 'Экскурсия', begin: (n, km) => `Аялдама саны: ${n}, түзу жолмен ${km}. Бастаймыз.`, first: 'Бірінші аялдама.', next: (m) => `Бұл жерден түзу жолмен ${m}.`, built: (y) => `Салынған жылы: ${y}.`, architect: (s) => `Сәулетшісі: ${s}.`, heritage: 'Ескерткіш ретінде қорғалады.', address: (s) => `Мекенжайы: ${s}.`, end: (n) => `Аялдама саны: ${n}. Экскурсия аяқталды.`, none: 'Экскурсияға дерек аз', noneText: (s) => `${s}: картада атауы мен сипаттамасы бар орын тым аз. Әңгімені ойдан шығармаймын.`, mute: 'Серверде бұл тілге дауыс жоқ, мәтінді оқыңыз.' },
  then: {
    title: (s) => `${s}: бұрын және қазір`, text: (a) => `${a} жылдан бастап дерегі бар бірінші және соңғы жылды салыстырамын.`, none: 'Салыстыратын дерек жоқ', noneText: (s) => `${s}: жылдар бойынша дерек тек елдерде бар, 1990 жылдан бері. Картада күні көрсетілген ескі суреттер жоқ.`,
    row: (a, y1, b, y2) => `${a} (${y1}) → ${b} (${y2})`, limits: 'Көрсеткіштердің жылдары әртүрлі: мәні бар бірінші және соңғы жыл алынады.', chart: 'График', quakes: (s) => `Бір айдағы жер сілкіністері: ${s}`, ask: (s) => `${s} бір айдағы жер сілкіністері`,
  },
  showcase: { start: 'Витрина режимі', text: 'Карта қалалар мен оқиғаларды өзі көрсетеді. Шығу: кез келген түрту немесе перне.', exit: 'Шығу үшін басыңыз', now: 'Қазір әлемде', city: 'Әлем қалалары', day: 'бір тәулікте', noData: 'Жаңа оқиға жоқ, қалаларды көрсетемін' },
  script: {
    title: 'Өз көрсету сценарийіңіз', text: 'Бір жол: орын, сызықша, мәтініңіз. Орынсыз жол бүкіл планетаны көрсетеді.', sample: 'Алматы — Мұнда бас кеңсеміз\nАстана — Екінші филиал көктемде ашылды\n— Біз бүкіл әлемде жұмыс істейміз', label: 'Сценарий', play: 'Көрсету', empty: 'Сценарий әзірге бос', emptyText: '«Менің көрсету сценарийім» деп, орындар мен сөздерді жазыңыз.', lost: (s) => `Табылмады: ${s}`, lostText: 'Атауын түзетіңіз немесе жолды алып тастаңыз.', kept: 'Сценарий осы браузерде сақталады.', order: 'Менің сценарийімді көрсет', many: (n) => `${n} жолдан аспасын`,
  },
  brand: { title: 'Есептердегі компания стилі', text: 'Логотип, атау және түс PDF пен PowerPoint-қа қойылады. Тек осы браузерде сақталады.', name: 'Компания атауы', color: 'Жоғарғы жолақ түсі', logo: 'Логотип таңдау', drop: 'Логотипті алып тастау', reset: 'Әдеттегі түрін қайтару', bad: 'Бұл файл сурет болып ашылмайды', full: 'Браузерде логотипке орын жетпейді', preview: 'Есептің жоғарғы бөлігі осындай болады', page: 'Есеп' },
  widget: {
    title: 'Сайтыңызға арналған карта', text: 'Кодты бетке қойыңыз. Карта қазір тұрған жерінен ашылады.', code: 'Қою коды', copy: 'Кодты көшіру', copied: 'Код көшірілді', size: 'Өлшемі', frame: 'Jafari Maps картасы', sizes: { small: 'Кіші', wide: 'Толық ені', tall: 'Биік' },
    none: 'Қазір барлық сайтқа қоюға тыйым салынған.', open: 'Карта тек әкімші рұқсат еткен сайттарда көрінеді. Ол мұны өз атынан кіріп, сол сұраумен жасайды.', private: 'Бұл сервердегі карта тек кіргеннен кейін ашылады, сондықтан бөгде сайтта кіруді сұрайды.', sites: 'Рұқсат етілген сайттар', hint: 'Әр жолда біреуі, мысалы https://example.kz. Бос тізім бәріне тыйым салады.', save: 'Тізімді сақтау', saved: 'Тізім сақталды', bad: (s) => `Сайт мекенжайына ұқсамайды: ${s}`, failed: 'Сақтау мүмкін болмады', local: 'Бұл сервердің мекенжайы тек сіздің желіде көрінеді. Интернеттегі сайтқа HTTPS бар ашық мекенжай керек.',
  },
};

const en: DeckDict = {
  slides: {
    making: (n, all) => `Slide ${n} of ${all}`, ready: 'The presentation is ready', text: (n) => `${plural('en', n, { one: 'slide', other: 'slides' })}. Words, tables and bars can be edited in PowerPoint, the map is a picture.`,
    again: 'Download again', about: 'What should the slides be about?', aboutText: 'Name a country or a city, for example “Make a PowerPoint about Kazakhstan”, or open a table.', none: 'There is nothing to tell', noneText: 'This server has no data about such a place.',
    data: 'Data', all: 'All places', top: (c) => `The most: ${c}`, sources: 'Sources', made: (s) => `Made on ${s}`, sub: 'A story with maps', own: 'Your file', rows: 'Rows', placed: 'On the map', sum: (c) => `Sum: ${c}`, avg: (c) => `Average: ${c}`,
  },
  branches: {
    title: (n) => `Report on places: ${n}`, making: (n, all) => `Preparing ${n} of ${all}`, ready: 'The report is ready', text: (n, pictures) => `Places in the report: ${n}, with a picture of the map: ${pictures}. The others have only data.`,
    whole: 'All places', need: 'There are no places for a report', needText: 'Open a table with branches or save places in “My places”.',
    coords: 'Coordinates', address: 'Address', weather: 'Weather for 72 hours', near: 'Nearby', calm: 'No dangerous events were found nearby', people: (km) => `People within ${km} km`, noWeather: 'no forecast', worst: 'Need attention',
    line: (a, b, wind, rain) => `${a} to ${b} °C, gusts up to ${wind} m/s, precipitation ${rain} mm`,
    limits: 'Events: earthquakes, fires, storms and eruptions of the last days. A silent source does not mean there is no danger. The forecast and the number of people come from models.', more: (n) => `Places left out: ${n}`, rough: 'The place is approximate',
  },
  chart: {
    what: 'What should I draw?', whatText: 'For example: “Chart of the population of Kazakhstan”, “Chart of the temperature in Astana” or, with a table open, “Chart of revenue by city”.', none: 'There are no data for a chart', noneText: 'I do not draw a line that would be made up.',
    years: (a, b) => `Years: ${a}–${b}`, last: (at, v) => `The last value (${at}): ${v}.`, change: (v) => `The change over the whole time: ${v}.`, forecast: 'An hourly forecast, not measurements.', others: (n) => `The first ${n} are shown.`,
    temperature: 'Temperature', wind: 'Wind', gusts: 'Wind gusts', precipitation: 'Precipitation', humidity: 'Humidity', pressure: 'Pressure',
  },
  tour: { kind: 'Tour', begin: (n, km) => `Stops: ${n}, ${km} in a straight line. Let us begin.`, first: 'The first stop.', next: (m) => `It is ${m} from here in a straight line.`, built: (y) => `Built in: ${y}.`, architect: (s) => `Architect: ${s}.`, heritage: 'Protected as a monument.', address: (s) => `Address: ${s}.`, end: (n) => `There were ${plural('en', n, { one: 'stop', other: 'stops' })}. The tour is over.`, none: 'Too little data for a tour', noneText: (s) => `${s}: the map has too few places with a name and a description. I will not make a story up.`, mute: 'The server has no voice for this language, please read the text.' },
  then: {
    title: (s) => `${s}: then and now`, text: (a) => `The first and the last year that have data are compared, beginning with ${a}.`, none: 'There is nothing to compare with', noneText: (s) => `${s}: only countries have data by year, since 1990. The map has no pictures of past dates.`,
    row: (a, y1, b, y2) => `${a} (${y1}) → ${b} (${y2})`, limits: 'The years differ: for each indicator the first and the last year with a value are taken.', chart: 'Chart', quakes: (s) => `Earthquakes in a month: ${s}`, ask: (s) => `Earthquakes in ${s} for the month`,
  },
  showcase: { start: 'Showcase mode', text: 'The map shows cities and events by itself. To leave, touch anything or press a key.', exit: 'Press to leave', now: 'In the world now', city: 'Cities of the world', day: 'in a day', noData: 'There are no fresh events, cities are shown' },
  script: {
    title: 'Your own show', text: 'One line: a place, a dash, your words. A line without a place shows the whole planet.', sample: 'Almaty — Here is our main office\nAstana — The second branch opened in spring\n— We work all over the world', label: 'Script', play: 'Show', empty: 'The script is empty', emptyText: 'Say “My show script” and write places and words.', lost: (s) => `Not found: ${s}`, lostText: 'Correct the name or remove the line.', kept: 'The script is kept in this browser.', order: 'Play my script', many: (n) => `Not more than ${n} lines`,
  },
  brand: { title: 'The company style in reports', text: 'The logo, the name and the colour go into PDF and PowerPoint. They are kept only in this browser.', name: 'Company name', color: 'Colour of the header', logo: 'Choose a logo', drop: 'Remove the logo', reset: 'Back to the usual look', bad: 'This file does not open as a picture', full: 'The browser has no room for the logo', preview: 'This is how the header of a report looks', page: 'Report' },
  widget: {
    title: 'A map for your site', text: 'Put the code on a page. The map opens where it stands now.', code: 'Embed code', copy: 'Copy the code', copied: 'The code is copied', size: 'Size', frame: 'Map by Jafari Maps', sizes: { small: 'Small', wide: 'Full width', tall: 'Tall' },
    none: 'No site may embed the map now.', open: 'The map is shown only on the sites that an administrator has allowed. They do it with the same request under their account.', private: 'The map of this server opens only after signing in, so another site would show a request to sign in.', sites: 'Allowed sites', hint: 'One in a line, for example https://example.kz. An empty list allows nobody.', save: 'Save the list', saved: 'The list is saved', bad: (s) => `This does not look like the address of a site: ${s}`, failed: 'It could not be saved', local: 'The address of this server is seen only in your network. A site on the internet needs an open address with HTTPS.',
  },
};
export const deckDict: Record<Language, DeckDict> = { ru, kk, en };
