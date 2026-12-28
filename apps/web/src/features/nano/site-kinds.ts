import type { Language } from '@jafari/maps';

/** What a place may be looked for, and what of the map tells about it. The names are those of the catalogue, crates/maps-server/src/catalog/table.rs. */
export type Site = 'pharmacy' | 'coffee' | 'restaurant' | 'fast_food' | 'bakery' | 'grocery' | 'school' | 'kindergarten' | 'dentist' | 'clinic' | 'gym' | 'beauty' | 'flowers' | 'pickup' | 'clothes' | 'bank' | 'post' | 'library' | 'playground' | 'charging' | 'fuel' | 'car_wash' | 'car_repair';
export type Draw = 'stops' | 'shops' | 'study' | 'health' | 'food';
interface Layer {
  id: string;
  categories: readonly string[];
}
interface Kind {
  /** In the words of a request, any case. */
  words: string;
  rivals: readonly Layer[];
  /** What brings people by. */
  draws: readonly Draw[];
  /** How far people go for it, metres in a straight line. */
  radius: number;
  /** Parts of the mark: people near, people for one such place, what brings people by. The sum is 100. */
  weights: readonly [number, number, number];
  /** Of many, "аптек", and one, "аптека". */
  many: Record<Language, string>;
  one: Record<Language, string>;
}
const layer = (id: string, ...categories: string[]): Layer => ({ id, categories });
const DAILY = [40, 35, 25] as const;
const TREAT = [25, 25, 50] as const;
const PUBLIC = [30, 70, 0] as const;

export const KINDS: Record<Site, Kind> = {
  pharmacy: { words: 'аптек\\p{L}*|дәріхана\\p{L}*|pharmac(?:y|ies)|drugstores?|chemists?', rivals: [layer('pharmacies')], draws: ['stops', 'shops', 'health'], radius: 700, weights: DAILY, many: { ru: 'аптек', kk: 'дәріхана', en: 'pharmacies' }, one: { ru: 'аптеку', kk: 'дәріхана', en: 'pharmacy' } },
  coffee: { words: 'коф(?:ейн|е-поинт|е-бар)\\p{L}*|кофе(?:\\s+с\\s+собой)?|кафе|кофехана\\p{L}*|дәмхана\\p{L}*|(?:coffee(?:\\s*(?:shop|house|bar|point)s?)?|caf[eé]s?)', rivals: [layer('food', 'cafe')], draws: ['stops', 'shops', 'study'], radius: 600, weights: TREAT, many: { ru: 'кафе и кофеен', kk: 'кафе мен кофехана', en: 'cafés' }, one: { ru: 'кафе или кофейню', kk: 'кафе не кофехана', en: 'café' } },
  fast_food: { words: 'фаст-?\\s?фуд\\p{L}*|шаурм\\p{L}*|донер\\p{L}*|бургерн\\p{L}*|пиццери\\p{L}*|fast\\s*food(?:\\s+(?:place|restaurant)s?)?|burger\\s+(?:place|joint)s?|pizzerias?', rivals: [layer('food', 'fast_food')], draws: ['stops', 'shops', 'study'], radius: 600, weights: TREAT, many: { ru: 'точек фастфуда', kk: 'фастфуд', en: 'fast food places' }, one: { ru: 'фастфуд', kk: 'фастфуд', en: 'fast food place' } },
  restaurant: { words: 'ресторан\\p{L}*|столов\\p{L}*|мейрамхана\\p{L}*|асхана\\p{L}*|restaurants?|canteens?|diners?', rivals: [layer('food', 'restaurant')], draws: ['stops', 'shops', 'study'], radius: 800, weights: TREAT, many: { ru: 'ресторанов', kk: 'мейрамхана', en: 'restaurants' }, one: { ru: 'ресторан', kk: 'мейрамхана', en: 'restaurant' } },
  bakery: { words: 'пекарн\\p{L}*|булочн\\p{L}*|кондитерск\\p{L}*|наубайхана\\p{L}*|baker(?:y|ies)', rivals: [layer('shops', 'specialty_food')], draws: ['stops', 'shops'], radius: 600, weights: DAILY, many: { ru: 'пекарен и продуктовых лавок', kk: 'наубайхана мен азық-түлік дүкені', en: 'bakeries and food shops' }, one: { ru: 'пекарню', kk: 'наубайхана', en: 'bakery' } },
  clothes: { words: '(?:магазин\\p{L}*|бутик\\p{L}*)\\s+(?:одежд|обув)\\p{L}*|киім\\s+дүкен\\p{L}*|(?:clothes|clothing|shoe)\\s+(?:shop|store)s?', rivals: [layer('shops', 'clothes')], draws: ['stops', 'shops', 'food'], radius: 800, weights: TREAT, many: { ru: 'магазинов одежды и обуви', kk: 'киім дүкені', en: 'clothes shops' }, one: { ru: 'магазин одежды', kk: 'киім дүкені', en: 'clothes shop' } },
  flowers: { words: '(?:магазин\\p{L}*\\s+)?(?:цвет(?:ов|ы)|цветочн\\p{L}*)(?:\\s+магазин\\p{L}*)?|гүл\\s+дүкен\\p{L}*|flower\\s+(?:shop|store)s?|florists?', rivals: [layer('shops', 'gifts')], draws: ['stops', 'shops', 'health'], radius: 700, weights: DAILY, many: { ru: 'магазинов цветов и подарков', kk: 'гүл мен сыйлық дүкені', en: 'flower and gift shops' }, one: { ru: 'магазин цветов', kk: 'гүл дүкені', en: 'flower shop' } },
  grocery: { words: '(?:продуктов\\p{L}*\\s+)?(?:магазин\\p{L}*|супермаркет\\p{L}*|минимаркет\\p{L}*)(?:\\s+(?:продуктов|у\\s+дома))?|(?:азық-түлік\\s+)?дүкен\\p{L}*|супермаркет\\p{L}*|(?:grocery|convenience|food)?\\s*(?:shop|store)s?|supermarkets?|grocer(?:y|ies)', rivals: [layer('shops', 'supermarket', 'convenience')], draws: ['stops'], radius: 600, weights: [45, 40, 15], many: { ru: 'продуктовых магазинов', kk: 'азық-түлік дүкені', en: 'grocery shops' }, one: { ru: 'продуктовый магазин', kk: 'азық-түлік дүкені', en: 'grocery shop' } },
  kindergarten: { words: 'детск\\p{L}*\\s+сад\\p{L}*|детсад\\p{L}*|садик\\p{L}*|балабақша\\p{L}*|kindergartens?|nurser(?:y|ies)|daycares?', rivals: [layer('education', 'kindergarten')], draws: [], radius: 800, weights: PUBLIC, many: { ru: 'детских садов', kk: 'балабақша', en: 'kindergartens' }, one: { ru: 'детский сад', kk: 'балабақша', en: 'kindergarten' } },
  school: { words: 'школ\\p{L}*|мектеп\\p{L}*|schools?', rivals: [layer('education', 'school')], draws: [], radius: 1000, weights: PUBLIC, many: { ru: 'школ', kk: 'мектеп', en: 'schools' }, one: { ru: 'школу', kk: 'мектеп', en: 'school' } },
  dentist: { words: 'стоматолог\\p{L}*|зубн\\p{L}*(?:\\s+(?:клиник|кабинет)\\p{L}*)?|тіс\\s+(?:емхана|дәрігер)\\p{L}*|dentists?|dental\\s+(?:clinic|office)s?', rivals: [layer('health', 'dentist')], draws: ['stops', 'shops'], radius: 1000, weights: DAILY, many: { ru: 'стоматологий', kk: 'стоматология', en: 'dentists' }, one: { ru: 'стоматологию', kk: 'стоматология', en: 'dental clinic' } },
  clinic: { words: 'поликлиник\\p{L}*|клиник\\p{L}*|больниц\\p{L}*|медцентр\\p{L}*|емхана\\p{L}*|аурухана\\p{L}*|clinics?|hospitals?|medical\\s+cent(?:er|re)s?', rivals: [layer('health', 'clinic', 'hospital', 'doctors')], draws: [], radius: 1500, weights: PUBLIC, many: { ru: 'клиник и больниц', kk: 'емхана мен аурухана', en: 'clinics and hospitals' }, one: { ru: 'клинику', kk: 'емхана', en: 'clinic' } },
  gym: { words: 'фитнес\\p{L}*(?:[\\s-]*(?:клуб|зал|центр)\\p{L}*)?|спортзал\\p{L}*|тренаж[её]рн\\p{L}*(?:\\s+зал\\p{L}*)?|жаттығу\\s+зал\\p{L}*|gyms?|fitness(?:\\s+(?:club|cent(?:er|re))s?)?', rivals: [layer('sport', 'fitness', 'sports_centre')], draws: ['stops', 'shops'], radius: 1000, weights: DAILY, many: { ru: 'фитнес-клубов и спорткомплексов', kk: 'фитнес-клуб пен спорт кешені', en: 'gyms and sports centres' }, one: { ru: 'фитнес-клуб', kk: 'фитнес-клуб', en: 'gym' } },
  beauty: { words: 'салон\\p{L}*(?:\\s+красоты)?|парикмахерск\\p{L}*|барбершоп\\p{L}*|шаштараз\\p{L}*|сұлулық\\s+салон\\p{L}*|(?:beauty|hair)\\s+salons?|barber\\s*(?:shop)?s?|hairdressers?', rivals: [layer('shops', 'beauty')], draws: ['stops', 'shops'], radius: 700, weights: DAILY, many: { ru: 'салонов и парикмахерских', kk: 'сұлулық салоны мен шаштараз', en: 'beauty salons and hairdressers' }, one: { ru: 'салон красоты', kk: 'сұлулық салоны', en: 'beauty salon' } },
  pickup: { words: 'пункт\\p{L}*\\s+(?:выдачи|самовывоза)(?:\\s+заказов)?|пвз|постамат\\p{L}*|тапсырыс\\p{L}*\\s+беру\\s+(?:пункт|орн)\\p{L}*|pick-?\\s?up\\s+(?:point|location)s?|parcel\\s+(?:locker|shop)s?', rivals: [layer('shops', 'pickup'), layer('city', 'post')], draws: ['stops', 'shops'], radius: 600, weights: DAILY, many: { ru: 'пунктов выдачи и почт', kk: 'тапсырыс беру орны мен пошта', en: 'pick-up points and post offices' }, one: { ru: 'пункт выдачи заказов', kk: 'тапсырыс беру орны', en: 'pick-up point' } },
  bank: { words: 'банкомат\\p{L}*|банк\\p{L}*|atms?|banks?', rivals: [layer('finance', 'bank', 'atm')], draws: ['stops', 'shops', 'food'], radius: 700, weights: DAILY, many: { ru: 'банков и банкоматов', kk: 'банк пен банкомат', en: 'banks and ATMs' }, one: { ru: 'банк или банкомат', kk: 'банк не банкомат', en: 'bank or ATM' } },
  post: { words: 'почт(?:а|у|ы|ов\\p{L}*)(?:\\s+отделени\\p{L}*)?|пошта\\p{L}*|post\\s+offices?', rivals: [layer('city', 'post')], draws: [], radius: 1000, weights: PUBLIC, many: { ru: 'почт', kk: 'пошта', en: 'post offices' }, one: { ru: 'почту', kk: 'пошта', en: 'post office' } },
  library: { words: 'библиотек\\p{L}*|кітапхана\\p{L}*|librar(?:y|ies)', rivals: [layer('city', 'library')], draws: [], radius: 1200, weights: PUBLIC, many: { ru: 'библиотек', kk: 'кітапхана', en: 'libraries' }, one: { ru: 'библиотеку', kk: 'кітапхана', en: 'library' } },
  playground: { words: 'детск\\p{L}*\\s+площад\\p{L}*|балалар\\s+алаң\\p{L}*|playgrounds?', rivals: [layer('parks', 'playground')], draws: [], radius: 500, weights: PUBLIC, many: { ru: 'детских площадок', kk: 'балалар алаңы', en: 'playgrounds' }, one: { ru: 'детскую площадку', kk: 'балалар алаңы', en: 'playground' } },
  charging: { words: '(?:электро)?заряд(?:к|н)\\p{L}*(?:\\s+станци\\p{L}*)?(?:\\s+для\\s+электромобил\\p{L}*)?|зарядтау\\s+(?:станция|бекет)\\p{L}*|(?:ev\\s+)?charg(?:ing\\s+(?:station|point)|er)s?', rivals: [layer('charging')], draws: ['shops', 'food'], radius: 1500, weights: DAILY, many: { ru: 'зарядных станций', kk: 'зарядтау станциясы', en: 'charging stations' }, one: { ru: 'зарядную станцию', kk: 'зарядтау станциясы', en: 'charging station' } },
  car_wash: { words: 'автомойк\\p{L}*|мойк\\p{L}*|көлік\\s+жуу\\p{L}*|car\\s+wash(?:es)?', rivals: [layer('fuel', 'car_wash')], draws: ['shops'], radius: 1500, weights: DAILY, many: { ru: 'автомоек', kk: 'көлік жуу орны', en: 'car washes' }, one: { ru: 'автомойку', kk: 'көлік жуу орны', en: 'car wash' } },
  car_repair: { words: 'автосервис\\p{L}*|сто|шиномонтаж\\p{L}*|автомастерск\\p{L}*|автосервис\\p{L}*|(?:car|auto)\\s+(?:repair(?:\\s+shop)?|service|workshop)s?', rivals: [layer('fuel', 'car_repair', 'tyres')], draws: ['shops'], radius: 1500, weights: DAILY, many: { ru: 'автосервисов', kk: 'автосервис', en: 'car repair shops' }, one: { ru: 'автосервис', kk: 'автосервис', en: 'car repair shop' } },
  fuel: { words: 'азс|(?:авто)?заправ\\p{L}*(?:\\s+станци\\p{L}*)?|жанармай\\s+(?:бекет|станция)\\p{L}*|(?:gas|petrol|filling)\\s+stations?', rivals: [layer('fuel', 'fuel_station')], draws: [], radius: 2000, weights: [40, 60, 0], many: { ru: 'заправок', kk: 'жанармай бекеті', en: 'fuel stations' }, one: { ru: 'заправку', kk: 'жанармай бекеті', en: 'fuel station' } },
};

export const DRAWS: Record<Draw, readonly Layer[]> = {
  stops: [layer('transit', 'bus_stop', 'tram_stop', 'subway_station', 'bus_station'), layer('stations', 'railway_station', 'railway_halt')],
  shops: [layer('shops', 'mall', 'supermarket', 'market', 'convenience')],
  study: [layer('education', 'university', 'college', 'school')],
  health: [layer('health', 'hospital', 'clinic')],
  food: [layer('food', 'restaurant', 'cafe', 'fast_food')],
};
