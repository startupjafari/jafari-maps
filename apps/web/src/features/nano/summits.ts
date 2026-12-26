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
  summit('Талгар', 'Талғар шыңы', 'Talgar', 77.335, 43.12, 'Талгар', /^(пик )?талгар/, 'KAZ'),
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
];
export const summitOf = (name: string) => SUMMITS.find((s) => s.said.test(name.toLowerCase().replace(/^(гор[аы]|тау|mount|mt) /, '')));
