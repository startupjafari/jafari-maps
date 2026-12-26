import type { Language } from '@jafari/maps';

/** The page that a customer opens, features/arrival. */
const ru = {
  title: 'Прибытие груза', comes: (at: string) => `Прибудет около ${at}`, left: (time: string, way: string) => `Осталось ${time}, ${way}`, arrived: (at: string) => `Груз прибыл в ${at}`,
  to: 'Куда', noData: 'Машина ещё не вышла на связь', noDataText: 'Время появится, как только она сообщит о себе.', noWay: 'Время прибытия сейчас не посчитать', stale: (at: string) => `Машина молчит с ${at}: время может измениться.`, at: (at: string) => `По данным на ${at}`,
  over: 'Ссылка не действует', overText: 'Срок вышел, её отозвали, или адрес скопирован не полностью. Спросите новую у того, кто её прислал.', trouble: 'Нет связи с сервером. Попробую ещё раз сама.', note: 'Без пробок: время — по дорогам карты и разрешённым скоростям. Обновляется каждые 30 секунд.', until: (at: string) => `Ссылка действует до ${at}`,
};
export type ArrivalDict = typeof ru;
const kk: ArrivalDict = {
  title: 'Жүктің келуі', comes: (at) => `Шамамен ${at} келеді`, left: (time, way) => `Қалды: ${time}, ${way}`, arrived: (at) => `Жүк ${at} келді`,
  to: 'Қайда', noData: 'Көлік әлі байланысқа шықпады', noDataText: 'Көлік дерек жібергенде уақыт көрінеді.', noWay: 'Келу уақытын қазір есептеу мүмкін емес', stale: (at) => `Көлік ${at} бастап үнсіз: уақыт өзгеруі мүмкін.`, at: (at) => `${at} дерегі бойынша`,
  over: 'Сілтеме жарамсыз', overText: 'Мерзімі өтті, қайтарып алынды немесе мекенжай толық көшірілмеді. Жаңасын жіберген адамнан сұраңыз.', trouble: 'Сервермен байланыс жоқ. Өзім қайталаймын.', note: 'Кептеліссіз: уақыт карта жолдары мен рұқсат етілген жылдамдық бойынша. Әр 30 секунд сайын жаңарады.', until: (at) => `Сілтеме ${at} дейін жарамды`,
};
const en: ArrivalDict = {
  title: 'Delivery arrival', comes: (at) => `Arrives at about ${at}`, left: (time, way) => `${time} left, ${way}`, arrived: (at) => `Arrived at ${at}`,
  to: 'To', noData: 'The vehicle has not reported yet', noDataText: 'The time appears as soon as it does.', noWay: 'The arrival time cannot be told now', stale: (at) => `The vehicle has been silent since ${at}: the time may change.`, at: (at) => `As of ${at}`,
  over: 'This link does not work', overText: 'It has expired, was revoked, or was not copied whole. Ask the sender for a new one.', trouble: 'No connection to the server. It will be tried again by itself.', note: 'Without traffic: by the roads of the map and speed limits. Updated every 30 seconds.', until: (at) => `The link works until ${at}`,
};
export const arrivalDict: Record<Language, ArrivalDict> = { ru, kk, en };
