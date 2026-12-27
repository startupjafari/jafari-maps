import type { Language, LngLat } from '@jafari/maps';
import type { Continent } from './cities';

/** Well known summits: where they are and what the index calls them. How high they are is asked of the map. */
export interface Summit {
  names: Record<Language, string>;
  at: LngLat;
  /** What finds it in the index: a few are written there only in the letters of their country. */
  q: string;
  /** What people call it. */
  said: RegExp;
  /** It is the highest one, or among the highest, of these countries and continents. */
  of: readonly (string | Continent | 'world')[];
}
const summit = (ru: string, kk: string, en: string, lon: number, lat: number, q: string, said: RegExp, ...of: Summit['of'][number][]): Summit => ({ names: { ru, kk, en }, at: [lon, lat], q, said, of });
export const SUMMITS: readonly Summit[] = [
  summit('Эверест', 'Эверест', 'Everest', 86.925, 27.988, 'Everest', /^(эверест|джомолунгма|сагарматха|everest|chomolungma)/, 'world', 'asia', 'NPL', 'CHN'),
  summit('К2', 'К2', 'K2', 76.513, 35.882, '乔戈里峰', /^([kк]-?2|чогори|chogori)/, 'world', 'asia', 'PAK'),
  summit('Канченджанга', 'Канченджанга', 'Kangchenjunga', 88.147, 27.703, 'Канченджанга', /^(канченджанг|kangchenjunga)/, 'world', 'asia', 'IND'),
  summit('Лхоцзе', 'Лхоцзе', 'Lhotse', 86.933, 27.962, 'Лхоцзе', /^(лхоцзе|lhotse)/, 'world', 'asia'),
  summit('Макалу', 'Макалу', 'Makalu', 87.089, 27.89, 'Макалу', /^(макалу|makalu)/, 'world', 'asia'),
  summit('Хан-Тенгри', 'Хан Тәңірі', 'Khan Tengri', 80.1747, 42.2108, 'Хан-Тенгри', /^(хан.?(тенгри|тәңірі)|khan.?tengri)/, 'KAZ'),
  summit('Талгар', 'Талғар шыңы', 'Talgar', 77.335, 43.12, 'Талгар', /^(?:(?:пик )?талгар|талғар шың|talgar$)/, 'KAZ'),
  summit('Белуха', 'Мұзтау', 'Belukha', 86.59, 49.807, 'Белуха', /^(белух|мұзтау|belukha)/, 'KAZ'),
  summit('Пик Победы', 'Жеңіс шыңы', 'Jengish Chokusu', 80.13, 42.035, 'пик Победы', /^(пик побед|побед[аыу]$|жеңіс шың|jengish|pobeda)/, 'KGZ'),
  summit('Эльбрус', 'Эльбрус', 'Elbrus', 42.439, 43.355, 'Эльбрус', /^(эльбрус|elbrus)/, 'RUS', 'europe'),
  summit('Монблан', 'Монблан', 'Mont Blanc', 6.8652, 45.8327, 'Монблан', /^(мон ?блан|mont ?blanc)/, 'FRA', 'ITA'),
  summit('Килиманджаро', 'Килиманджаро', 'Kilimanjaro', 37.354, -3.0764, 'Uhuru Peak', /^(килиманджаро|kilimanjaro|ухуру)/, 'africa', 'TZA'),
  summit('Аконкагуа', 'Аконкагуа', 'Aconcagua', -70.012, -32.6531, 'Aconcagua', /^(аконкагуа|aconcagua)/, 'south', 'ARG'),
  summit('Денали', 'Денали', 'Denali', -151.006, 63.0691, 'Denali', /^(денали|мак-?кинли|denali|mckinley)/, 'north', 'USA'),
  summit('Маттерхорн', 'Маттерхорн', 'Matterhorn', 7.6586, 45.9764, 'Matterhorn', /^(маттерхорн|matterhorn)/),
  summit('Фудзи', 'Фудзи', 'Fuji', 138.7274, 35.3606, 'Фудзияма', /^(фудзи|фудзияма|fuji|fujisan)/, 'JPN'),
  summit('Арарат', 'Арарат', 'Ararat', 44.298, 39.702, 'Ararat', /^(арарат|ararat)/, 'TUR'),
  summit('Пунчак-Джая', 'Пунчак-Джая', 'Puncak Jaya', 137.1586, -4.0789, 'Mount Puncak Jaya', /^(?:пунчак.?джая|puncak.?jaya)(?![а-яa-z]{3})/, 'IDN'),
  summit('Кинабалу', 'Кинабалу', 'Kinabalu', 116.5583, 6.0753, 'Кинабалу', /^(?:кинабалу|kinabalu)(?![а-яa-z]{3})/, 'MYS'),
  summit('Апо', 'Апо', 'Mount Apo', 125.2708, 6.9875, 'Mount Apo', /^((?:апо|apo)$)/, 'PHL'),
  summit('Фаншипан', 'Фаншипан', 'Fansipan', 103.775, 22.3033, 'Fansipan', /^(?:фаншипан|fansipan)(?![а-яa-z]{3})/, 'VNM'),
  summit('Халласан', 'Халласан', 'Hallasan', 126.5292, 33.3617, 'Халласан', /^(?:халласан|hallasan)(?![а-яa-z]{3})/, 'KOR'),
  summit('Косцюшко', 'Косцюшко', 'Mount Kosciuszko', 148.2633, -36.4558, 'Косцюшко', /^(?:косцюшко|kosciuszko)(?![а-яa-z]{3})/, 'AUS'),
  summit('Аораки', 'Аораки', 'Aoraki', 170.1418, -43.595, 'Aoraki', /^(?:аораки|aoraki)(?![а-яa-z]{3})/, 'NZL'),
  summit('Орисаба', 'Орисаба', 'Pico de Orizaba', -97.2683, 19.0303, 'Орисаба', /^(?:орисаба|pico.?de.?orizaba)(?![а-яa-z]{3})/, 'MEX'),
  summit('Логан', 'Логан', 'Mount Logan', -140.4056, 60.5672, 'Mount Logan', /^((?:логан|logan)$)/, 'CAN'),
  summit('Пику-да-Неблина', 'Пику-да-Неблина', 'Pico da Neblina', -66.0053, 0.8008, 'Пику-да-Неблина', /^(?:пику.?да.?неблина|pico.?da.?neblina)(?![а-яa-z]{3})/, 'BRA'),
  summit('Уаскаран', 'Уаскаран', 'Huascarán', -77.6042, -9.1217, 'Уаскаран', /^(?:уаскаран|huascarán)(?![а-яa-z]{3})/, 'PER'),
  summit('Охос-дель-Саладо', 'Охос-дель-Саладо', 'Ojos del Salado', -68.5411, -27.1092, 'Ojos del Salado', /^(?:охос.?дель.?саладо|ojos.?del.?salado)(?![а-яa-z]{3})/, 'CHL'),
  summit('Чимборасо', 'Чимборасо', 'Chimborazo', -78.8175, -1.4692, 'Chimborazo', /^(?:чимборасо|chimborazo)(?![а-яa-z]{3})/, 'ECU'),
  summit('Сахама', 'Сахама', 'Sajama', -68.8833, -18.1081, 'Sajama', /^(?:сахама|sajama)(?![а-яa-z]{3})/, 'BOL'),
  summit('Тейде', 'Тейде', 'Teide', -16.6425, 28.2725, 'Teide', /^(?:тейде|teide)(?![а-яa-z]{3})/, 'ESP'),
  summit('Дюфур', 'Дюфур', 'Dufourspitze', 7.8669, 45.9369, 'Dufourspitze', /^((?:дюфур|dufourspitze)$)/, 'CHE'),
  summit('Гросглокнер', 'Гросглокнер', 'Großglockner', 12.6939, 47.0742, 'Großglockner', /^(?:гросглокнер|großglockner)(?![а-яa-z]{3})/, 'AUT'),
  summit('Цугшпитце', 'Цугшпитце', 'Zugspitze', 10.9853, 47.4211, 'Zugspitze', /^(?:цугшпитце|zugspitze)(?![а-яa-z]{3})/, 'DEU'),
  summit('Олимп', 'Олимп', 'Olympus', 22.3586, 40.0856, 'Mytikas', /^(?:олимп|olympus)(?![а-яa-z]{3})/, 'GRC'),
  summit('Бен-Невис', 'Бен-Невис', 'Ben Nevis', -5.0036, 56.7969, 'Ben Nevis', /^(?:бен.?невис|ben.?nevis)(?![а-яa-z]{3})/, 'GBR'),
  summit('Галлхёпигген', 'Галлхёпигген', 'Galdhøpiggen', 8.3125, 61.6364, 'Галлхёпигген', /^(?:галлхёпигген|galdhøpiggen)(?![а-яa-z]{3})/, 'NOR'),
  summit('Кебнекайсе', 'Кебнекайсе', 'Kebnekaise', 18.5164, 67.9031, 'Kebnekaise', /^(?:кебнекайсе|kebnekaise)(?![а-яa-z]{3})/, 'SWE'),
  summit('Рысы', 'Рысы', 'Rysy', 20.0881, 49.1794, 'Рысы', /^((?:рысы|rysy)$)/, 'POL'),
  summit('Мусала', 'Мусала', 'Musala', 23.5853, 42.1792, 'Мусала', /^(?:мусала|musala)(?![а-яa-z]{3})/, 'BGR'),
  summit('Молдовяну', 'Молдовяну', 'Moldoveanu', 24.7361, 45.5997, 'Moldoveanu', /^(?:молдовяну|moldoveanu)(?![а-яa-z]{3})/, 'ROU'),
  summit('Пику', 'Пику', 'Ponta do Pico', -28.3993, 38.4683, 'Пику', /^((?:пику|ponta.?do.?pico)$)/, 'PRT'),
  summit('Хваннадальсхнукур', 'Хваннадальсхнукур', 'Hvannadalshnúkur', -16.6783, 64.0144, 'Hvannadalshnúkur', /^(?:хваннадальсхнукур|hvannadalshnúkur)(?![а-яa-z]{3})/, 'ISL'),
  summit('Шхара', 'Шхара', 'Shkhara', 43.1119, 43.0006, 'Шхара', /^(?:шхара|shkhara)(?![а-яa-z]{3})/, 'GEO'),
  summit('Арагац', 'Арагац', 'Aragats', 44.1945, 40.5306, 'Aragats', /^(?:арагац|aragats)(?![а-яa-z]{3})/, 'ARM'),
  summit('Базардюзю', 'Базардузу', 'Bazardüzü', 47.8583, 41.2217, 'Bazardüzü', /^(?:базард[юу]з[юу]|bazardüzü)(?![а-яa-z]{3})/, 'AZE'),
  summit('Демавенд', 'Демавенд', 'Damavand', 52.1092, 35.9556, 'Демавенд', /^(?:демавенд|damavand)(?![а-яa-z]{3})/, 'IRN'),
  summit('Ношак', 'Ношақ', 'Noshaq', 71.8283, 36.4322, 'Noshaq', /^(?:ноша[кқ]|noshaq)(?![а-яa-z]{3})/, 'AFG'),
  summit('Пик Исмоила Сомони', 'Исмоил Сомони шыңы', 'Ismoil Somoni Peak', 72.0117, 38.9439, 'Ismoil Somoni Peak', /^(?:(?:пик )?исмоила? сомони|ismoil.?somoni)/, 'TJK'),
  summit('Хуйтэн', 'Хуйтэн', 'Khüiten', 87.8192, 49.1456, 'Khüiten', /^(?:хуйтэн|khüiten)(?![а-яa-z]{3})/, 'MNG'),
  summit('Гора Святой Екатерины', 'Әулие Екатерина тауы', 'Mount Catherine', 33.9554, 28.5097, 'Mount Catherine', /^(?:святой екатерины|әулие екатерина|catherine)(?![а-яa-z]{3})/, 'EGY'),
  summit('Тубкаль', 'Тубкаль', 'Toubkal', -7.9156, 31.0597, 'Toubkal', /^(?:тубкаль|toubkal)(?![а-яa-z]{3})/, 'MAR'),
  summit('Рас-Дашэн', 'Рас-Дашэн', 'Ras Dashen', 38.3725, 13.2372, 'Ras Dashen', /^(?:рас.?дашэн|ras.?dashen)(?![а-яa-z]{3})/, 'ETH'),
  summit('Кения', 'Кения', 'Mount Kenya', 37.3083, -0.1508, 'Batian', /^(?:батиан|batian)/, 'KEN'),
  summit('Мафади', 'Мафади', 'Mafadi', 29.3581, -29.2017, 'Mafadi', /^(?:мафади|mafadi)(?![а-яa-z]{3})/, 'ZAF'),
  summit('Камерун', 'Камерун', 'Mount Cameroon', 9.1703, 4.2167, 'Mount Cameroon', /^(?:вулкан камерун|фако|fako)/, 'CMR'),
];
export const summitOf = (name: string) => SUMMITS.find((s) => s.said.test(name.toLowerCase().replace(/^(гор[аы]|тау|mount|mt) /, '')));
