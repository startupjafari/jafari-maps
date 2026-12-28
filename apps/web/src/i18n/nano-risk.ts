import type { Kind } from '../features/command/model';

type Kinds = Record<Kind, string>;
/** Dangers: what has happened, who is within, smoke, water, help, leaving, the journal of those on duty and drills. */
const ru = {
  kinds: { earthquake: 'Землетрясения', fire: 'Горячие точки', flood: 'Наводнения', storm: 'Ураганы', volcano: 'Извержения', weather: 'Погода', air: 'Воздух', infrastructure: 'Инфраструктура', internal: 'Внутренние события' } as Kinds,
  one: { earthquake: 'землетрясение', fire: 'горячая точка', flood: 'наводнение', storm: 'ураган', volcano: 'извержение', weather: 'погода', air: 'грязный воздух', infrastructure: 'авария', internal: 'событие' } as Kinds,
  within: (km: string) => `в радиусе ${km}`, time: (days: number) => (days === 1 ? 'за сутки' : days === 7 ? 'за неделю' : `за ${days} дн.`), nobody: 'не отмечено', unknown: 'нет данных',
  straight: 'Расстояния — по прямой.', from: (km: string, who: string) => `${km} от места «${who}»`,
  news: {
    some: (p: string, time: string, n: string) => `${p}: ${time} событий — ${n}`, none: (p: string, time: string) => `${p}: ${time} опасных событий в данных нет`,
    fires: 'Горячие точки видит спутник: это пожары, но и заводы с факелами.', missing: (what: string) => `Не знаю: ${what} — таких данных сейчас нет.`,
    how: 'Искал вокруг места: землетрясения, наводнения и извержения до 300 км, пожары до 50 км, ураганы до 500 км, если вы не назвали своё расстояние.', limits: 'Аварии, преступления и новости карта не знает.',
  },
  who: {
    title: (p: string, n: string, km: string) => `В зоне ${km}: около ${n} жителей · ${p}`, titleUnknown: (p: string, km: string) => `Зона ${km} · ${p}`, none: 'Не нашёл опасного события', noneText: 'Назовите место или событие, например: «Кто в зоне пожара у Риддера».',
    school: 'Школа', marks: { schools: 'Школы', hospitals: 'Больницы' }, supposed: 'Такого события рядом в данных нет: посчитал круг вокруг места, как если бы оно случилось там.', people: 'Жителей', schools: 'Школ', kindergartens: 'Детских садов', hospitals: 'Больниц', stations: 'Пожарных частей', list: (what: string, far: string) => `${what}, ${far}`,
    zone: (km: string, own: boolean) => (own ? `Радиус ${km} назвали вы.` : `Радиус ${km} взят по виду и силе события, это не граница опасности.`), how: 'Жители — сумма клеток сетки Kontur (400 м), центр которых в круге. Школы и больницы — объекты OpenStreetMap в том же круге.',
    limits: 'Это живущие там, а не те, кто там сейчас. На карте могут быть не все школы и больницы.', most: 'Больше 100 км не считаю: взял 100.',
  },
  smoke: {
    supposed: (p: string) => `Пожара рядом в данных нет: считаю, как если бы горело в месте «${p}».`,
    title: (side: string, km: string) => `Дым понесёт ${side}, за сутки до ${km}`, short: (side: string, km: string, h: string) => `Дым понесёт ${side}, за ${h} ч до ${km}`, still: 'Ветра почти нет: дым останется рядом',
    text: 'Это простая оценка по прогнозу ветра, а не модель рассеяния: сколько будет дыма и насколько он опасен, она не говорит.', row: (h: string) => `Через ${h} ч`, value: (side: string, km: string, v: string) => `${side}, ${km}, ветер ${v}`, town: (n: string) => `у места ${n}`,
    how: 'Каждый час точка сдвигается на скорость ветра в 10 м от земли в том месте, куда она пришла. По бокам добавлено по 20°.', limits: 'Прогноз ветра — раз в 6 часов; рельеф, высота подъёма дыма и осадки не учтены.', area: 'Куда может дойти', way: 'Путь по ветру', source: (p: string) => `Откуда: ${p}.`,
  },
  flood: {
    title: (p: string, m: string, km2: string) => `${p}: при подъёме на ${m} под водой окажется ${km2}`, none: (p: string, m: string) => `${p}: при подъёме на ${m} вода никуда не выйдет`, noWater: (p: string) => `Рядом нет воды: ${p}`, noWaterText: 'В этом квадрате на карте нет ни реки, ни озера, ни моря. Назовите место у воды.', noRelief: 'Для этого места нет подробного рельефа',
    text: 'Это геометрия по рельефу, а не прогноз: вода поднята на столько метров и растеклась туда, где земля ниже и есть путь.', people: 'Живёт в этой зоне', schools: 'Школ в зоне', hospitals: 'Больниц в зоне', deep: 'Глубже 2 м', below: 'Ниже реки или озера уже сейчас', square: (km: string) => `Квадрат ${km}`,
    how: (m: string) => `Шаг сетки ${m}. Поверхность воды — высота ближайшей воды карты плюс подъём; затоплено то, что ниже неё и связано с водой.`, limits: 'Дамбы и валы, стоки, течение и время не учтены: узкой дамбы в рельефе нет. Рельеф включает дома и деревья.', edge: 'За краем квадрата не считал.', shallow: 'до 1 м', middle: '1–2 м', deeper: 'глубже 2 м',
  },
  help: {
    title: (p: string, what: string, km: string) => `${p}: ближайшая больница — ${what}, ${km}`, none: (p: string) => `${p}: больниц в 50 км на карте нет`, hospital: 'Больница', fire: 'Пожарная часть', police: 'Полиция',
    shelter: 'Убежищ гражданской обороны в данных карты нет: спросите адрес в акимате или по номеру 112.', call: 'Если есть угроза, звоните 112.', note: '© OpenStreetMap. Расстояния по прямой; работает ли место сейчас, карта не знает.',
  },
  leave: {
    title: (a: string, b: string, km: string, time: string) => `${a} → ${b}: ${km}, ${time}, в объезд зоны`, plain: (a: string, b: string, km: string, time: string) => `${a} → ${b}: ${km}, ${time}`, large: (km: string) => `Зона слишком велика, чтобы искать объезд: дорога идёт по ней ${km}. Назовите меньший радиус.`, inside: (km: string) => `Объезда не нашлось: дорога идёт по зоне ${km}.`, start: (km: string) => `Начало пути — в самой зоне, по ней ${km}.`,
    clear: (km: string) => `Дорога не ближе ${km} от события.`, noEvent: 'Опасного события рядом в данных нет, поэтому это обычная дорога.', steps: { danger: 'Опасность', zone: 'Зона объезда', people: 'Живёт в зоне', way: 'Дорога', time: 'В пути без пробок', to: 'Куда' }, none: (a: string) => `Дорога из места «${a}» не построилась`,
    limits: 'Перекрытия дорог, пробки и решения властей карта не знает: следуйте указаниям спасателей и 112.', chosen: 'Город я выбрал сам: ближайший за пределами зоны.', how: 'Зона — круг вокруг события; маршрут строится по дорогам OpenStreetMap так, чтобы в неё не заходить.', event: 'Зона объезда', route: 'Дорога',
  },
  channels: {
    title: 'Предупреждения вне карты', off: 'Отправка выключена', offText: 'Telegram, почту и webhook включает администратор: по умолчанию сервер никуда ничего не отправляет.', on: (n: string) => `Работает каналов: ${n}`, onText: 'Сервер сам шлёт предупреждения по правилам ситуационного центра.', signIn: 'Войдите, чтобы увидеть, что настроено.', setup: 'Настроить', is: (on: boolean): string => (on ? 'включён' : 'выключен'), ask: 'Каналы видит администратор: он скажет, куда идут предупреждения.',
    mail: 'Ваш адрес для личных писем', mailHint: 'Сводки и ответы приходят на него. Адрес хранится зашифрованным.', mailOff: 'Личная почта на этом сервере не включена.', save: 'Сохранить', forget: 'Забыть адрес', saved: 'Адрес сохранён', forgotten: 'Адрес забыт',
  },
  journal: { which: 'Это об учении или о настоящей работе?', whichText: 'Идёт учение, а исправить запись потом нельзя.', real: 'Настоящая работа',
    title: 'Дежурный журнал', count: (n: string) => `Последних записей: ${n}. Записи только добавляются, исправить или удалить их нельзя.`, empty: 'Журнал пуст', emptyText: 'Здесь появятся принятые предупреждения, учения и ваши записи. Скажите: «Запиши в журнал: …».', signIn: 'Нужен вход', signInText: 'Журнал видят сотрудники организации.',
    added: 'Записано в журнал', viewer: 'Записывать могут редакторы', does: { acknowledged: 'Принято', note: 'Запись', drill_started: 'Учение начато', drill_ended: 'Учение окончено' }, add: 'Записать', field: 'Что сделано', all: 'Весь журнал', failed: 'Журнал не открылся',
  },
  drill: {
    mark: 'УЧЕНИЕ', check: (what: string, p: string) => `Начать учение: ${what} · ${p}?`, checkText: 'Событие условное. Все сотрудники увидят его на карте с пометкой «УЧЕНИЕ», каналы для учений получат сообщение. В события и предупреждения оно не попадёт.', start: 'Начать учение', stop: 'Закончить учение', started: (p: string) => `УЧЕНИЕ идёт · ${p}`, startedText: 'Отметки «принято» и записи ведите в журнале.', ended: 'Учение окончено', none: 'Учений сейчас нет', running: (n: string) => `Идут учения: ${n}`, radius: 'Зона', magnitude: (m: string) => `магнитуда ${m}`, where: 'Назовите место', whereText: 'Например: «Начни учебную тревогу: пожар в Риддере».', viewer: 'Учения начинают редакторы', viewerText: 'Попросите коллегу с правом редактора.', banner: 'УЧЕНИЕ. Событие условное, опасности нет.', by: (who: string, when: string) => `${who}, ${when}`,
  },
};
export type RiskDict = typeof ru;

const kk: RiskDict = {
  kinds: { earthquake: 'Жер сілкіністері', fire: 'Ыстық нүктелер', flood: 'Су тасқындары', storm: 'Дауылдар', volcano: 'Атқылаулар', weather: 'Ауа райы', air: 'Ауа', infrastructure: 'Инфрақұрылым', internal: 'Ішкі оқиғалар' },
  one: { earthquake: 'жер сілкінісі', fire: 'ыстық нүкте', flood: 'су тасқыны', storm: 'дауыл', volcano: 'атқылау', weather: 'ауа райы', air: 'лас ауа', infrastructure: 'апат', internal: 'оқиға' },
  within: (km) => `${km} радиуста`, time: (days) => (days === 1 ? 'бір тәулікте' : days === 7 ? 'бір аптада' : `${days} күнде`), nobody: 'тіркелмеді', unknown: 'дерек жоқ',
  straight: 'Қашықтық — түзу сызықпен.', from: (km, who) => `«${who}» орнынан ${km}`,
  news: {
    some: (p, time, n) => `${p}: ${time} ${n} оқиға`, none: (p, time) => `${p}: ${time} деректерде қауіпті оқиға жоқ`,
    fires: 'Ыстық нүктелерді спутник көреді: бұл өрттер, бірақ зауыттар мен алаулар да болуы мүмкін.', missing: (what) => `Білмеймін: ${what} — қазір мұндай дерек жоқ.`,
    how: 'Орын айналасынан іздедім: жер сілкінісі, су тасқыны және атқылау 300 км-ге дейін, өрт 50 км-ге дейін, дауыл 500 км-ге дейін, егер өз қашықтығыңызды айтпасаңыз.', limits: 'Апаттарды, қылмыстарды және жаңалықтарды карта білмейді.',
  },
  who: {
    title: (p, n, km) => `${km} аймақта шамамен ${n} тұрғын · ${p}`, titleUnknown: (p, km) => `${km} аймақ · ${p}`, none: 'Қауіпті оқиға таппадым', noneText: 'Орынды немесе оқиғаны атаңыз, мысалы: «Риддердегі өрт аймағында кім бар».',
    school: 'Мектеп', marks: { schools: 'Мектептер', hospitals: 'Ауруханалар' }, supposed: 'Деректерде маңда мұндай оқиға жоқ: сол жерде болғандай, орынның айналасындағы шеңберді есептедім.', people: 'Тұрғындар', schools: 'Мектептер', kindergartens: 'Балабақшалар', hospitals: 'Ауруханалар', stations: 'Өрт сөндіру бөлімдері', list: (what, far) => `${what}, ${far}`,
    zone: (km, own) => (own ? `${km} радиусты сіз айттыңыз.` : `${km} радиус оқиғаның түрі мен күшіне қарай алынды, бұл қауіп шекарасы емес.`), how: 'Тұрғындар — Kontur торының (400 м) ортасы шеңберге түскен ұяшықтарының қосындысы. Мектептер мен ауруханалар — сол шеңбердегі OpenStreetMap нысандары.',
    limits: 'Бұл — сонда тұратындар, қазір сонда жүргендер емес. Картада барлық мектеп пен аурухана болмауы мүмкін.', most: '100 км-ден артық есептемеймін: 100 алдым.',
  },
  smoke: {
    supposed: (p) => `Деректерде маңда өрт жоқ: «${p}» орнында жанып жатқандай есептеймін.`,
    title: (side, km) => `Түтін ${side} кетеді, тәулігіне ${km} дейін`, short: (side, km, h) => `Түтін ${side} кетеді, ${h} сағатта ${km} дейін`, still: 'Жел жоққа жақын: түтін маңайда қалады',
    text: 'Бұл — жел болжамы бойынша қарапайым баға, шашырау моделі емес: түтіннің қанша болатынын және қаншалық қауіпті екенін айтпайды.', row: (h) => `${h} сағаттан кейін`, value: (side, km, v) => `${side}, ${km}, жел ${v}`, town: (n) => `${n} маңы`,
    how: 'Нүкте әр сағат сайын өзі жеткен жердегі 10 м биіктіктегі жел жылдамдығымен жылжиды. Екі жағынан 20°-тан қосылды.', limits: 'Жел болжамы — 6 сағатта бір рет; рельеф, түтіннің көтерілу биіктігі мен жауын-шашын ескерілмеді.', area: 'Жетуі мүмкін жер', way: 'Жел бойымен жол', source: (p) => `Қайдан: ${p}.`,
  },
  flood: {
    title: (p, m, km2) => `${p}: су ${m} көтерілсе, ${km2} су астында қалады`, none: (p, m) => `${p}: су ${m} көтерілсе де, ешқайда шықпайды`, noWater: (p) => `Маңда су жоқ: ${p}`, noWaterText: 'Бұл шаршыда картада өзен де, көл де, теңіз де жоқ. Су маңындағы орынды атаңыз.', noRelief: 'Бұл жер үшін толық рельеф жоқ',
    text: 'Бұл — рельеф бойынша геометрия, болжам емес: су сонша метрге көтеріліп, жер төмен әрі жол бар жаққа жайылды.', people: 'Осы аймақта тұрады', schools: 'Аймақтағы мектептер', hospitals: 'Аймақтағы ауруханалар', deep: '2 м-ден терең', below: 'Қазірдің өзінде су деңгейінен төмен', square: (km) => `Шаршы ${km}`,
    how: (m) => `Тор қадамы ${m}. Су беті — картадағы ең жақын су биіктігі қосу көтерілу; одан төмен әрі сумен байланысқан жер су астында.`, limits: 'Бөгеттер мен үйінділер, ағынды су, ағыс пен уақыт ескерілмеді: тар бөгет рельефте жоқ. Рельефке үйлер мен ағаштар кіреді.', edge: 'Шаршы шетінен әрі есептемедім.', shallow: '1 м дейін', middle: '1–2 м', deeper: '2 м-ден терең',
  },
  help: {
    title: (p, what, km) => `${p}: ең жақын аурухана — ${what}, ${km}`, none: (p) => `${p}: картада 50 км ішінде аурухана жоқ`, hospital: 'Аурухана', fire: 'Өрт сөндіру бөлімі', police: 'Полиция',
    shelter: 'Карта деректерінде азаматтық қорғаныс панажайлары жоқ: мекенжайын әкімдіктен немесе 112 арқылы сұраңыз.', call: 'Қауіп болса, 112-ге қоңырау шалыңыз.', note: '© OpenStreetMap. Қашықтық түзу сызықпен; орынның қазір жұмыс істейтінін карта білмейді.',
  },
  leave: {
    title: (a, b, km, time) => `${a} → ${b}: ${km}, ${time}, аймақты айналып`, plain: (a, b, km, time) => `${a} → ${b}: ${km}, ${time}`, large: (km) => `Аймақ айналма жол іздеуге тым үлкен: жол оның ішімен ${km} жүреді. Кішірек радиус айтыңыз.`, inside: (km) => `Айналма жол табылмады: жол аймақтың ішімен ${km} жүреді.`, start: (km) => `Жолдың басы аймақтың өзінде, оның ішімен ${km}.`,
    clear: (km) => `Жол оқиғаға ${km} жақын келмейді.`, noEvent: 'Деректерде маңда қауіпті оқиға жоқ, сондықтан бұл — әдеттегі жол.', steps: { danger: 'Қауіп', zone: 'Айналып өтетін аймақ', people: 'Аймақта тұрады', way: 'Жол', time: 'Кептеліссіз уақыт', to: 'Қайда' }, none: (a) => `«${a}» орнынан жол құрылмады`,
    limits: 'Жолдардың жабылуын, кептелісті және билік шешімдерін карта білмейді: құтқарушылардың және 112 нұсқауын орындаңыз.', chosen: 'Қаланы өзім таңдадым: аймақтан тыс ең жақыны.', how: 'Аймақ — оқиға айналасындағы шеңбер; бағыт OpenStreetMap жолдарымен оған кірмейтіндей құрылады.', event: 'Айналып өтетін аймақ', route: 'Жол',
  },
  channels: {
    title: 'Картадан тыс ескертулер', off: 'Жіберу өшірулі', offText: 'Telegram, пошта және webhook-ты әкімші қосады: әдепкіде сервер ешқайда ештеңе жібермейді.', on: (n) => `Жұмыс істейтін арна: ${n}`, onText: 'Сервер жағдай орталығының ережелері бойынша ескертулерді өзі жібереді.', signIn: 'Не бапталғанын көру үшін кіріңіз.', setup: 'Баптау', is: (on) => (on ? 'қосулы' : 'өшірулі'), ask: 'Арналарды әкімші көреді: ескертулердің қайда баратынын сол айтады.',
    mail: 'Жеке хаттарға арналған мекенжайыңыз', mailHint: 'Оған мәліметтер мен жауаптар келеді. Мекенжай шифрланып сақталады.', mailOff: 'Бұл серверде жеке пошта қосылмаған.', save: 'Сақтау', forget: 'Мекенжайды ұмыту', saved: 'Мекенжай сақталды', forgotten: 'Мекенжай ұмытылды',
  },
  journal: { which: 'Бұл жаттығу туралы ма, әлде нақты жұмыс па?', whichText: 'Жаттығу жүріп жатыр, ал жазбаны кейін түзетуге болмайды.', real: 'Нақты жұмыс',
    title: 'Кезекші журналы', count: (n) => `Соңғы жазбалар: ${n}. Жазбалар тек қосылады, оларды түзетуге не жоюға болмайды.`, empty: 'Журнал бос', emptyText: 'Мұнда қабылданған ескертулер, жаттығулар және жазбаларыңыз шығады. «Журналға жаз: …» деңіз.', signIn: 'Кіру қажет', signInText: 'Журналды ұйым қызметкерлері көреді.',
    added: 'Журналға жазылды', viewer: 'Жазуды редакторлар жасай алады', does: { acknowledged: 'Қабылданды', note: 'Жазба', drill_started: 'Жаттығу басталды', drill_ended: 'Жаттығу аяқталды' }, add: 'Жазу', field: 'Не істелді', all: 'Бүкіл журнал', failed: 'Журнал ашылмады',
  },
  drill: {
    mark: 'ОҚУ-ЖАТТЫҒУ', check: (what, p) => `Жаттығуды бастау керек пе: ${what} · ${p}?`, checkText: 'Оқиға шартты. Барлық қызметкер оны картада «ОҚУ-ЖАТТЫҒУ» белгісімен көреді, жаттығу арналары хабар алады. Ол оқиғалар мен ескертулерге түспейді.', start: 'Жаттығуды бастау', stop: 'Жаттығуды аяқтау', started: (p) => `ОҚУ-ЖАТТЫҒУ жүріп жатыр · ${p}`, startedText: 'Не істелгенін журналға жазып отырыңыз.', ended: 'Жаттығу аяқталды', none: 'Қазір жаттығу жоқ', running: (n) => `Жүріп жатқан жаттығу: ${n}`, radius: 'Аймақ', magnitude: (m) => `магнитудасы ${m}`, where: 'Орынды атаңыз', whereText: 'Мысалы: «Риддерде оқу дабылын баста: өрт».', viewer: 'Жаттығуды редакторлар бастайды', viewerText: 'Редактор құқығы бар әріптесіңізден сұраңыз.', banner: 'ОҚУ-ЖАТТЫҒУ. Оқиға шартты, қауіп жоқ.', by: (who, when) => `${who}, ${when}`,
  },
};

const en: RiskDict = {
  kinds: { earthquake: 'Earthquakes', fire: 'Hot spots', flood: 'Floods', storm: 'Storms', volcano: 'Eruptions', weather: 'Weather', air: 'Air', infrastructure: 'Infrastructure', internal: 'Internal events' },
  one: { earthquake: 'earthquake', fire: 'hot spot', flood: 'flood', storm: 'storm', volcano: 'eruption', weather: 'weather', air: 'dirty air', infrastructure: 'accident', internal: 'event' },
  within: (km) => `within ${km}`, time: (days) => (days === 1 ? 'in the last day' : days === 7 ? 'in the last week' : `in ${days} days`), nobody: 'none recorded', unknown: 'no data',
  straight: 'Distances are in a straight line.', from: (km, who) => `${km} from ${who}`,
  news: {
    some: (p, time, n) => `${p}: ${n} events ${time}`, none: (p, time) => `${p}: no dangerous events in the data ${time}`,
    fires: 'Hot spots are seen by a satellite: fires, but also plants and flares.', missing: (what) => `I do not know: ${what} – there are no such data now.`,
    how: 'I looked around the place: earthquakes, floods and eruptions up to 300 km, fires up to 50 km, storms up to 500 km, unless you named a distance.', limits: 'The map knows nothing of accidents, crimes and news.',
  },
  who: {
    title: (p, n, km) => `Within ${km}: about ${n} residents · ${p}`, titleUnknown: (p, km) => `Zone of ${km} · ${p}`, none: 'I found no dangerous event', noneText: 'Name a place or an event, for example: "Who is in the zone of the fire near Ridder".',
    school: 'School', marks: { schools: 'Schools', hospitals: 'Hospitals' }, supposed: 'There is no such event near in the data: I counted a circle around the place, as if it had happened there.', people: 'Residents', schools: 'Schools', kindergartens: 'Kindergartens', hospitals: 'Hospitals', stations: 'Fire stations', list: (what, far) => `${what}, ${far}`,
    zone: (km, own) => (own ? `You named the radius of ${km}.` : `The radius of ${km} is taken by the kind and strength of the event and is not the edge of the danger.`), how: 'Residents are the sum of the cells of the Kontur grid (400 m) with their middle in the circle. Schools and hospitals are objects of OpenStreetMap in the same circle.',
    limits: 'These are people who live there, not those who are there now. Not every school and hospital may be on the map.', most: 'I do not count beyond 100 km: I took 100.',
  },
  smoke: {
    supposed: (p) => `There is no fire near in the data: I count as if it burned at ${p}.`,
    title: (side, km) => `The smoke will go ${side}, up to ${km} in a day`, short: (side, km, h) => `The smoke will go ${side}, up to ${km} in ${h} h`, still: 'There is almost no wind: the smoke stays near',
    text: 'This is a simple estimate from the wind forecast and not a dispersion model: it does not say how much smoke there will be or how dangerous it is.', row: (h) => `In ${h} h`, value: (side, km, v) => `${side}, ${km}, wind ${v}`, town: (n) => `near ${n}`,
    how: 'Every hour the point moves by the speed of the wind at 10 m at the place it has come to. 20° are added to each side.', limits: 'The wind forecast is once in 6 hours; relief, the height of the smoke and rain are not taken into account.', area: 'Where it may come', way: 'Along the wind', source: (p) => `From: ${p}.`,
  },
  flood: {
    title: (p, m, km2) => `${p}: a rise of ${m} covers ${km2}`, none: (p, m) => `${p}: with a rise of ${m} the water goes nowhere`, noWater: (p) => `No water near ${p}`, noWaterText: 'There is no river, lake or sea on the map in this square. Name a place by the water.', noRelief: 'There is no detailed relief for this place',
    text: 'This is geometry on the relief and no forecast: the water is lifted by so many metres and spreads to where the ground is lower and there is a way.', people: 'People living in this area', schools: 'Schools in it', hospitals: 'Hospitals in it', deep: 'Deeper than 2 m', below: 'Below the water already now', square: (km) => `A square of ${km}`,
    how: (m) => `Step of the grid: ${m}. The surface is the height of the nearest water of the map plus the rise; what is lower and joined to the water is covered.`, limits: 'Dams and banks, drains, currents and time are not taken into account: a narrow dam is not in the relief. The relief has houses and trees in it.', edge: 'I did not count beyond the edge of the square.', shallow: 'up to 1 m', middle: '1–2 m', deeper: 'deeper than 2 m',
  },
  help: {
    title: (p, what, km) => `${p}: the nearest hospital is ${what}, ${km}`, none: (p) => `${p}: no hospital on the map within 50 km`, hospital: 'Hospital', fire: 'Fire station', police: 'Police',
    shelter: 'There are no civil defence shelters in the data of the map: ask the local authorities or 112.', call: 'In danger, call 112.', note: '© OpenStreetMap. Straight-line distances; the map does not know whether a place is open now.',
  },
  leave: {
    title: (a, b, km, time) => `${a} → ${b}: ${km}, ${time}, around the zone`, plain: (a, b, km, time) => `${a} → ${b}: ${km}, ${time}`, large: (km) => `The zone is too large to look for a way around: the road goes through it for ${km}. Name a smaller radius.`, inside: (km) => `No way around was found: the road goes through the zone for ${km}.`, start: (km) => `The way begins in the zone itself, ${km} of it.`,
    clear: (km) => `The road comes no nearer than ${km} to the event.`, noEvent: 'There is no dangerous event near in the data, so this is the usual road.', steps: { danger: 'Danger', zone: 'Zone to avoid', people: 'People living in it', way: 'Road', time: 'Time without traffic', to: 'To' }, none: (a) => `No road was found from ${a}`,
    limits: 'The map does not know closed roads, traffic and decisions of the authorities: follow the rescuers and 112.', chosen: 'I chose the city: the nearest one outside the zone.', how: 'The zone is a circle around the event; the route goes by the roads of OpenStreetMap so as not to enter it.', event: 'Zone to avoid', route: 'Road',
  },
  channels: {
    title: 'Warnings outside the map', off: 'Sending is off', offText: 'An administrator switches on Telegram, mail and webhooks: by default the server sends nothing anywhere.', on: (n) => `Channels at work: ${n}`, onText: 'The server itself sends warnings by the rules of the situation centre.', signIn: 'Sign in to see what is set up.', setup: 'Set up', is: (on) => (on ? 'on' : 'off'), ask: 'Channels are seen by an administrator, who can tell where warnings go.',
    mail: 'Your address for personal mail', mailHint: 'Briefs and answers come to it. The address is kept encrypted.', mailOff: 'Personal mail is not switched on on this server.', save: 'Save', forget: 'Forget the address', saved: 'The address is saved', forgotten: 'The address is forgotten',
  },
  journal: { which: 'Is it about the drill or about real work?', whichText: 'A drill is running, and an entry cannot be corrected later.', real: 'Real work',
    title: 'Duty log', count: (n) => `Last entries: ${n}. Entries are only added and cannot be changed or removed.`, empty: 'The log is empty', emptyText: 'Acknowledged warnings, drills and your entries will be here. Say: "Write in the log: …".', signIn: 'Sign in first', signInText: 'The log is seen by members of the organization.',
    added: 'Written in the log', viewer: 'Editors can write in it', does: { acknowledged: 'Acknowledged', note: 'Entry', drill_started: 'Drill started', drill_ended: 'Drill over' }, add: 'Write', field: 'What was done', all: 'The whole log', failed: 'The log did not open',
  },
  drill: {
    mark: 'DRILL', check: (what, p) => `Start a drill: ${what} · ${p}?`, checkText: 'The event is made up. Every member will see it on the map marked "DRILL", and channels for drills will get a message. It goes into no events and no warnings.', start: 'Start the drill', stop: 'End the drill', started: (p) => `DRILL is on · ${p}`, startedText: 'Write down in the log what is done.', ended: 'The drill is over', none: 'There are no drills now', running: (n) => `Drills running: ${n}`, radius: 'Zone', magnitude: (m) => `magnitude ${m}`, where: 'Name a place', whereText: 'For example: "Start a drill: fire in Ridder".', viewer: 'Editors start drills', viewerText: 'Ask a colleague who is an editor.', banner: 'DRILL. The event is made up, there is no danger.', by: (who, when) => `${who}, ${when}`,
  },
};
export const riskDict = { ru, kk, en };
