import type { Language } from '@jafari/maps';

/** How the answers to questions are made, and what they can not know: said to "why this answer?". */
export interface Way {
  method: string;
  limits: string;
}
export type WayOf = 'cities' | 'lands' | 'quake' | 'higher' | 'summits' | 'count' | 'weather' | 'people' | 'height' | 'about' | 'far' | 'risk' | 'pack' | 'when' | 'why';

export const howDict: Record<Language, Record<WayOf, Way>> = {
  ru: {
    cities: { method: 'Сравнены крупные города из списка карты: в каждом взято значение прогноза в точке города, затем города расставлены по порядку.', limits: 'небольшие города в сравнение не входят; прогноз — это расчёт модели, а не измерение.' },
    lands: { method: 'Сравнены официальные показатели стран за последний год, за который есть данные.', limits: 'страны без данных в списке не стоят; у разных стран год может отличаться.' },
    quake: { method: 'Среди событий источника за указанный срок выбрано самое сильное по магнитуде. Расстояние считается по поверхности Земли до эпицентра.', limits: 'первые оценки магнитуды могут уточняться; слабые толчки вдали от станций не видны.' },
    higher: { method: 'Высоты взяты из карты и из модели рельефа и сравнены.', limits: 'модель рельефа сглаживает острые вершины на десятки метров.' },
    summits: { method: 'Взяты вершины с высотой, подписанной в карте, и расставлены по высоте.', limits: 'вершина без подписанной высоты в список не попадёт.' },
    count: { method: 'Посчитаны события источника за указанный срок внутри области.', limits: 'граница страны проверяется по её контуру; то, чего источник не заметил, в счёт не входит.' },
    weather: { method: 'Взяты часы прогноза модели в ближайшей точке сетки: наименьшая и наибольшая температура, сильнейший порыв, сумма осадков.', limits: 'сетка прогноза — десятки километров: в горах и у воды погода может отличаться.' },
    people: { method: 'Число взято из статистики или из карты; если их нет, сложены жители квадратов сетки населения вокруг точки.', limits: 'сетка населения — оценка по спутникам и переписям, а не счёт людей сейчас.' },
    height: { method: 'Высота взята из карты, а если её там нет — из модели рельефа в этой точке.', limits: 'модель рельефа сглаживает острые вершины.' },
    about: { method: 'Собрано то, что известно о точке: карта, статистика, рельеф и прогноз.', limits: 'чего нет в этих данных, о том ответ не говорит.' },
    far: { method: 'По прямой — кратчайший путь по поверхности Земли. По дорогам — маршрут на машине по графу дорог.', limits: 'пробок, ремонта дорог и очередей на границе в расчёте нет.' },
    risk: { method: 'Для каждой угрозы посчитаны события в её радиусе за её срок, взяты сильнейшее и ближайшее. Вывод — по худшей из угроз.', limits: 'преступность, болезни, война и качество больниц не учитываются: таких данных нет.' },
    pack: { method: 'Вещи выбраны по прогнозу на ближайшие дни: холод, жара, дождь, ветер.', limits: 'прогноз — расчёт модели, за три дня он может измениться.' },
    when: { method: 'Часы прогноза оценены по температуре, ветру и осадкам; выбран лучший промежуток.', limits: 'пыль, пробки и закрытые дороги в оценку не входят.' },
    why: { method: 'Это готовое объяснение, написанное заранее, а не ответ модели.', limits: 'оно общее и не о конкретном событии.' },
  },
  kk: {
    cities: { method: 'Карта тізіміндегі ірі қалалар салыстырылды: әр қалада болжамның мәні алынып, қалалар ретімен қойылды.', limits: 'шағын қалалар салыстыруға кірмейді; болжам — өлшем емес, модель есебі.' },
    lands: { method: 'Елдердің дерек бар соңғы жылғы ресми көрсеткіштері салыстырылды.', limits: 'дерегі жоқ елдер тізімде тұрмайды; жылы елден елге өзгеше болуы мүмкін.' },
    quake: { method: 'Көрсетілген мерзімдегі дереккөз оқиғаларынан магнитудасы ең жоғарысы таңдалды. Қашықтық эпицентрге дейін Жер бетімен есептеледі.', limits: 'алғашқы магнитуда кейін нақтылануы мүмкін; станциялардан алыс әлсіз дүмпулер көрінбейді.' },
    higher: { method: 'Биіктіктер картадан және бедер моделінен алынып, салыстырылды.', limits: 'бедер моделі үшкір шыңдарды ондаған метрге тегістейді.' },
    summits: { method: 'Картада биіктігі жазылған шыңдар алынып, биіктігі бойынша қойылды.', limits: 'биіктігі жазылмаған шың тізімге кірмейді.' },
    count: { method: 'Көрсетілген мерзімде аймақ ішіндегі дереккөз оқиғалары саналды.', limits: 'ел шекарасы оның контурымен тексеріледі; дереккөз байқамағаны санаққа кірмейді.' },
    weather: { method: 'Ең жақын тор нүктесіндегі болжам сағаттары алынды: ең төмен және ең жоғары температура, ең күшті екпін, жауын-шашын қосындысы.', limits: 'болжам торы — ондаған километр: тауда және су маңында ауа райы өзгеше болуы мүмкін.' },
    people: { method: 'Сан статистикадан немесе картадан алынды; олар болмаса, нүкте айналасындағы халық торының тұрғындары қосылды.', limits: 'халық торы — жерсерік пен санақ бойынша баға, адамдардың қазіргі саны емес.' },
    height: { method: 'Биіктік картадан алынды, онда болмаса — осы нүктедегі бедер моделінен.', limits: 'бедер моделі үшкір шыңдарды тегістейді.' },
    about: { method: 'Нүкте туралы белгілі нәрсе жиналды: карта, статистика, бедер және болжам.', limits: 'бұл деректерде жоқ нәрсе туралы жауап айтпайды.' },
    far: { method: 'Түзу сызықпен — Жер бетіндегі ең қысқа жол. Жолмен — жол графы бойынша көлік маршруты.', limits: 'кептеліс, жол жөндеуі және шекарадағы кезек есепке алынбайды.' },
    risk: { method: 'Әр қауіп үшін оның радиусы мен мерзіміндегі оқиғалар саналып, ең күштісі мен ең жақыны алынды. Қорытынды — ең нашар қауіп бойынша.', limits: 'қылмыс, ауру, соғыс және ауруханалар сапасы ескерілмейді: мұндай дерек жоқ.' },
    pack: { method: 'Заттар алдағы күндердің болжамы бойынша таңдалды: суық, ыстық, жаңбыр, жел.', limits: 'болжам — модель есебі, үш күнде өзгеруі мүмкін.' },
    when: { method: 'Болжам сағаттары температура, жел және жауын-шашын бойынша бағаланып, ең жақсы аралық таңдалды.', limits: 'шаң, кептеліс және жабық жолдар бағаға кірмейді.' },
    why: { method: 'Бұл — алдын ала жазылған түсіндірме, модельдің жауабы емес.', limits: 'ол жалпы, нақты оқиға туралы емес.' },
  },
  en: {
    cities: { method: 'The large cities of the list of the map were compared: the forecast was taken at each city, then the cities were put in order.', limits: 'small towns are not compared; a forecast is a calculation of a model, not a measurement.' },
    lands: { method: 'Official figures of countries were compared for the last year that has data.', limits: 'countries without data are not in the list; the year may differ from country to country.' },
    quake: { method: 'The event with the greatest magnitude was chosen among those of the source for the period. The distance to the epicentre is measured over the surface of the Earth.', limits: 'first estimates of a magnitude may be revised; weak shocks far from stations are not seen.' },
    higher: { method: 'The heights were taken from the map and from the relief model and compared.', limits: 'the relief model smooths sharp summits by tens of metres.' },
    summits: { method: 'Summits with a height written in the map were taken and put in order.', limits: 'a summit without a written height is not in the list.' },
    count: { method: 'Events of the source for the period were counted inside the area.', limits: 'the border of a country is checked by its outline; what the source did not notice is not counted.' },
    weather: { method: 'The hours of the forecast were taken at the nearest point of its grid: the lowest and highest temperature, the strongest gust, the sum of precipitation.', limits: 'the grid of the forecast is tens of kilometres: in mountains and by water the weather may differ.' },
    people: { method: 'The number was taken from statistics or from the map; without them, the people of the squares of a population grid around the point were added up.', limits: 'the population grid is an estimate by satellites and censuses, not a count of people now.' },
    height: { method: 'The height was taken from the map, or, when it is not there, from the relief model at this point.', limits: 'the relief model smooths sharp summits.' },
    about: { method: 'What is known of the point was put together: the map, statistics, relief and the forecast.', limits: 'the answer says nothing of what is not in these data.' },
    far: { method: 'In a straight line it is the shortest way over the surface of the Earth. By road it is a route by car on the road graph.', limits: 'traffic, road works and queues at borders are not counted.' },
    risk: { method: 'For every threat the events within its radius and period were counted, and the strongest and the nearest were taken. The conclusion is by the worst of them.', limits: 'crime, diseases, war and the quality of hospitals are not considered: there are no such data.' },
    pack: { method: 'The things were chosen by the forecast for the next days: cold, heat, rain, wind.', limits: 'a forecast is a calculation of a model and may change in three days.' },
    when: { method: 'The hours of the forecast were rated by temperature, wind and precipitation, and the best stretch was chosen.', limits: 'dust, traffic and closed roads are not rated.' },
    why: { method: 'This is an explanation written beforehand, not an answer of the model.', limits: 'it is a general one, not about a particular event.' },
  },
};
