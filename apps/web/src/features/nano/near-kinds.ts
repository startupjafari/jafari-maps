import type { Language } from '@jafari/maps';
import type { LayerOf } from '../../lib/around';

/** What is looked for near a place: the words of a request, and where the map has it (crates/maps-server/src/catalog/table.rs). */
export interface NearKind {
  /** Any case and any of the three languages; endings are a part of it. */
  words: string;
  layers: readonly LayerOf[];
  /** One and many: "аптека", "аптек". */
  one: Record<Language, string>;
  many: Record<Language, string>;
  /** On the way of a car, metres to the side of the road that are still worth it. */
  aside?: number;
  /** People walk to it. */
  foot?: boolean;
}
const l = (id: string, ...categories: string[]): LayerOf => (categories.length ? { id, categories } : { id });
const k = (words: string, layers: readonly LayerOf[], ru: string, kk: string, en: string, more: Pick<NearKind, 'aside' | 'foot'> = {}): NearKind => {
  const [r1, r2] = ru.split('/') as [string, string];
  const [e1, e2] = en.split('/') as [string, string];
  return { words, layers, one: { ru: r1, kk, en: e1 }, many: { ru: r2, kk, en: e2 }, ...more };
};
const w = '\\p{L}*';
const FOOT = { foot: true } as const;

/** The first whose words stand in the request; what is told apart by one more word goes first. */
export const NEAR = {
  pharmacy: k(`аптек${w}|лекарств${w}|дәріхана${w}|дарихана${w}|pharmac(?:y|ies)|drugstores?|chemists?|medicines?`, [l('pharmacies')], 'аптека/аптек', 'дәріхана', 'pharmacy/pharmacies', FOOT),
  atm: k(`банкомат${w}|снять\\s+(?:деньги|наличные|нал)|atms?|cash\\s*(?:machine|point)s?`, [l('finance', 'atm')], 'банкомат/банкоматов', 'банкомат', 'ATM/ATMs', FOOT),
  exchange: k(`обменник${w}|обмен${w}\\s+валют${w}|валюта\\s+айырбаста${w}|айырбастау\\s+(?:пункт|бюро)${w}|(?:currency|money)\\s+exchanges?`, [l('finance', 'exchange')], 'обмен валюты/обменников', 'валюта айырбастау', 'currency exchange/exchanges', FOOT),
  bank: k(`банк(?:и|а|у|ов|е|ом|ам|ами|тер${w})?|banks?`, [l('finance', 'bank')], 'банк/банков', 'банк', 'bank/banks', FOOT),
  charging: k(`(?:электро)?заряд(?:к|н)${w}(?:\\s+станци${w})?|электрозаправ${w}|зарядта${w}(?:\\s+станция${w})?|(?:ev\\s+)?charg(?:ing|ers?)(?:\\s+(?:station|point)s?)?`, [l('charging')], 'зарядная станция/зарядных станций', 'зарядтау станциясы', 'charging station/charging stations', { aside: 2000 }),
  fuel: k(`азс|заправ(?:к|оч|ит)${w}(?:\\s+станци${w})?|автозаправ${w}|бензин${w}|бензоколонк${w}|агзс|жқс|жанармай${w}(?:\\s+(?:құю|бекет${w}|станция${w}))*|май\\s*құю${w}|(?:gas|petrol|fuel|filling)\\s*(?:stations?|pumps?)?`, [l('fuel', 'fuel_station')], 'АЗС/АЗС', 'жанармай бекеті', 'fuel station/fuel stations', { aside: 1000 }),
  car_wash: k(`автомо(?:йк|ек)${w}|мойк${w}|көлік\\s+жуу${w}|автожуу${w}|car\\s*wash(?:es)?`, [l('fuel', 'car_wash')], 'автомойка/автомоек', 'автожуу', 'car wash/car washes', { aside: 1000 }),
  tyres: k(`шиномонтаж${w}|шина\\s+жөнде${w}|вулканизац${w}|tyres?|tires?(?:\\s+(?:shop|repair)s?)?`, [l('fuel', 'tyres', 'car_repair')], 'шиномонтаж/шиномонтажей', 'шина жөндеу', 'tyre shop/tyre shops', { aside: 1500 }),
  car_repair: k(`автосервис${w}|сто(?![\\p{L}\\p{N}\\s]*\\d)|автомастерск${w}|автожөнде${w}|көлік\\s+жөнде${w}|car\\s+(?:repair|service)s?|mechanics?|garages?`, [l('fuel', 'car_repair')], 'автосервис/автосервисов', 'автосервис', 'car repair/car repairs', { aside: 1500 }),
  parking: k(`парков(?:к|оч)${w}|стоянк${w}|автотұрақ${w}|тұрақ(?:тар)?|parking(?:\\s+(?:lots?|places?|spaces?))?|car\\s*parks?`, [l('parking')], 'парковка/парковок', 'автотұрақ', 'car park/car parks', FOOT),
  coffee: k(`кофейн${w}|коф(?:е|еёк|еек)|кофехана${w}|coffee(?:\\s*(?:shop|house|bar)s?)?`, [l('food', 'cafe')], 'кофейня/кофеен', 'кофехана', 'coffee shop/coffee shops', FOOT),
  cafe: k(`кафе${w}|дәмхана${w}|caf[eé]s?`, [l('food', 'cafe', 'restaurant', 'fast_food')], 'кафе/кафе', 'кафе', 'café/cafés', FOOT),
  restaurant: k(`ресторан${w}|мейрамхана${w}|restaurants?`, [l('food', 'restaurant')], 'ресторан/ресторанов', 'мейрамхана', 'restaurant/restaurants', FOOT),
  bar: k(`бар(?:ы|ов|а|е|ами)?|паб${w}|барлар${w}|bars?|pubs?`, [l('food', 'bar')], 'бар/баров', 'бар', 'bar/bars', FOOT),
  food: k(`поесть|покушать|перекусить|пообедать|поужинать|позавтракать|еда|еды|еду|едой|фаст\\s*фуд${w}|столов(?:ая|ую|ой|ые|ых)|тамақ(?:тан${w}|\\s+іш${w}|\\s+же${w})?|асхана${w}|eat|food|lunch|dinner|breakfast|snacks?|canteens?|places?\\s+to\\s+eat`, [l('food', 'cafe', 'restaurant', 'fast_food')], 'место, где поесть/мест, где поесть', 'тамақтанатын орын', 'place to eat/places to eat', { foot: true, aside: 1500 }),
  bakery: k(`пекарн${w}|булочн${w}|наубайхана${w}|baker(?:y|ies)`, [l('shops', 'specialty_food')], 'пекарня или магазин еды/пекарен и магазинов еды', 'наубайхана не азық дүкені', 'bakery or food shop/bakeries and food shops', FOOT),
  mall: k(`торгов\\p{L}*\\s+(?:центр|комплекс)${w}|трц|тц|молл${w}|сауда\\s+(?:орталы|үй)${w}|(?:shopping\\s+)?malls?|shopping\\s+cent(?:er|re)s?`, [l('shops', 'mall')], 'торговый центр/торговых центров', 'сауда орталығы', 'mall/malls'),
  market: k(`рын(?:ок|к)${w}|базар${w}|markets?|bazaars?`, [l('shops', 'market')], 'рынок/рынков', 'базар', 'market/markets'),
  grocery: k(`продукт(?:ы|ов|ам|овый|овые|овых)${w}(?:\\s+магазин${w})?|супермаркет${w}|гастроном${w}|минимаркет${w}|азық-түлік(?:\\s+дүкен${w})?|grocer(?:y|ies)(?:\\s+(?:store|shop)s?)?|supermarkets?|convenience\\s+stores?`, [l('shops', 'supermarket', 'convenience')], 'продуктовый магазин/продуктовых магазинов', 'азық-түлік дүкені', 'grocery store/grocery stores', { foot: true, aside: 1000 }),
  pickup: k(`пункт${w}\\s+выдачи|пвз|постамат${w}|pick-?\\s?up\\s+points?|parcel\\s+lockers?`, [l('shops', 'pickup')], 'пункт выдачи/пунктов выдачи', 'тапсырыс беру орны', 'pick-up point/pick-up points', FOOT),
  hairdresser: k(`парикмахерск${w}|барбершоп${w}|салон${w}\\s+красоты|подстричься|шаштараз${w}|сұлулық\\s+салон${w}|hairdressers?|barber\\s*shops?|barbers?|beauty\\s+salons?`, [l('shops', 'beauty')], 'парикмахерская или салон/парикмахерских и салонов', 'шаштараз', 'hairdresser/hairdressers', FOOT),
  flowers: k(`цветочн${w}(?:\\s+магазин${w})?|купить\\s+цветы|гүл\\s+(?:дүкен|сатып)${w}|florists?|flower\\s+shops?`, [l('shops', 'gifts')], 'цветы и подарки/магазинов цветов и подарков', 'гүл мен сыйлық дүкені', 'flower or gift shop/flower and gift shops', FOOT),
  shop: k(`магазин${w}|дүкен${w}|shops?|stores?`, [l('shops')], 'магазин/магазинов', 'дүкен', 'shop/shops', FOOT),
  dentist: k(`стоматолог${w}|зубн${w}(?:\\s+(?:врач|клиник)${w})?|тіс\\s+(?:дәрігер|емхана)${w}|dentists?|dental\\s+clinics?`, [l('health', 'dentist')], 'стоматология/стоматологий', 'стоматология', 'dentist/dentists'),
  vet: k(`ветеринар${w}(?:\\s+(?:клиник|емхана)${w})?|ветклиник${w}|vets?|veterinar${w}(?:\\s+clinics?)?`, [l('health', 'veterinary')], 'ветклиника/ветклиник', 'ветеринарлық клиника', 'vet/vets'),
  hospital: k(`больниц${w}|госпитал${w}|травмпункт${w}|ауруxана${w}|аурухана${w}|hospitals?|emergency\\s+rooms?`, [l('health', 'hospital')], 'больница/больниц', 'аурухана', 'hospital/hospitals'),
  clinic: k(`поликлиник${w}|клиник${w}|медцентр${w}|медицинск${w}\\s+центр${w}|емхана${w}|clinics?|doctors?`, [l('health', 'clinic', 'doctors')], 'клиника/клиник и поликлиник', 'емхана', 'clinic/clinics'),
  kindergarten: k(`детск${w}\\s+сад${w}|детсад${w}|садик${w}|балабақша${w}|балабакша${w}|kindergartens?|nurser(?:y|ies)|preschools?`, [l('education', 'kindergarten')], 'детский сад/детских садов', 'балабақша', 'kindergarten/kindergartens'),
  university: k(`университет${w}|вуз(?:ы|ов|а)?|институт(?:ы|ов|а)?|академи[яй]|жоғары\\s+оқу\\s+орын${w}|universit(?:y|ies)`, [l('education', 'university')], 'университет/университетов', 'университет', 'university/universities'),
  college: k(`колледж${w}|техникум${w}|colleges?`, [l('education', 'college')], 'колледж/колледжей', 'колледж', 'college/colleges'),
  school: k(`школ${w}|гимнази${w}|лице[йяев]${w}|мектеп${w}|мектеб${w}|schools?`, [l('education', 'school')], 'школа/школ', 'мектеп', 'school/schools'),
  hostel: k(`хостел${w}|hostels?`, [l('hotels', 'hostel')], 'хостел/хостелов', 'хостел', 'hostel/hostels', { aside: 3000 }),
  camp: k(`кемпинг${w}|camp(?:ing|sites?|s)?|campgrounds?`, [l('hotels', 'camp')], 'кемпинг/кемпингов', 'кемпинг', 'campsite/campsites', { aside: 5000 }),
  hotel: k(`гостиниц${w}|отел(?:ь|и|я|ей|е|ем|ями|ям|ях)|мотел${w}|ночл(?:ег|еж)${w}|переночевать|ночёвк${w}|ночевк${w}|қонақ\\s*үй${w}|конак\\s*уй${w}|түнейтін|түнеу${w}|қонатын|hotels?|motels?|lodgings?|accommodations?|places?\\s+to\\s+(?:sleep|stay)|overnight(?:\\s+stays?)?`, [l('hotels', 'hotel', 'hostel', 'guest_house', 'motel', 'resort')], 'гостиница/гостиниц', 'қонақүй', 'hotel/hotels', { aside: 3000 }),
  toilet: k(`туалет${w}|уборн(?:ая|ую)|дәретхана${w}|toilets?|restrooms?|wc|loo|bathrooms?`, [l('city', 'toilets')], 'туалет/туалетов', 'дәретхана', 'toilet/toilets', { foot: true, aside: 1000 }),
  water_tap: k(`питьев${w}\\s+вод${w}|ауыз\\s+су${w}|drinking\\s+(?:water|fountains?)`, [l('city', 'drinking_water')], 'питьевая вода/мест с питьевой водой', 'ауыз су', 'drinking water/places with drinking water', FOOT),
  post: k(`почт(?:а|ы|у|е|овое|овые|овых)${w}(?:\\s+отделени${w})?|казпочт${w}|пошта${w}|post\\s+offices?`, [l('city', 'post')], 'почта/почтовых отделений', 'пошта', 'post office/post offices', FOOT),
  police: k(`полици[яюией]${w}|отдел${w}\\s+полиции|police(?:\\s+stations?)?`, [l('city', 'police')], 'полиция/отделов полиции', 'полиция', 'police station/police stations'),
  fire_station: k(`пожарн(?:ая|ые|ую|ых)\\s+(?:част|станц)${w}|өрт\\s+сөндіру\\s+бөлім${w}|fire\\s+stations?`, [l('city', 'fire_station')], 'пожарная часть/пожарных частей', 'өрт сөндіру бөлімі', 'fire station/fire stations'),
  library: k(`библиотек${w}|кітапхана${w}|librar(?:y|ies)`, [l('city', 'library')], 'библиотека/библиотек', 'кітапхана', 'library/libraries'),
  worship: k(`мечет${w}|церк(?:овь|ви|вей)|храм(?:ы|ов|а)?|мешіт${w}|шіркеу${w}|mosques?|church(?:es)?|temples?`, [l('city', 'worship')], 'мечеть или храм/мечетей и храмов', 'мешіт не ғибадатхана', 'place of worship/places of worship'),
  townhall: k(`акимат${w}|мэри[яию]|әкімдік${w}|town\\s+halls?|city\\s+halls?`, [l('government', 'townhall')], 'акимат/акиматов', 'әкімдік', 'town hall/town halls'),
  embassy: k(`посольств${w}|консульств${w}|елшілік${w}|консулдық${w}|embass(?:y|ies)|consulates?`, [l('government', 'embassy')], 'посольство или консульство/посольств и консульств', 'елшілік', 'embassy/embassies'),
  metro: k(`(?:станци${w}\\s+)?метро|метрополитен${w}|(?:subway|metro|underground|tube)(?:\\s+stations?)?`, [l('transit', 'subway_station')], 'станция метро/станций метро', 'метро станциясы', 'metro station/metro stations', FOOT),
  bus_station: k(`автовокзал${w}|автостанци${w}|автобекет${w}|bus\\s+(?:station|terminal)s?`, [l('transit', 'bus_station')], 'автовокзал/автовокзалов', 'автовокзал', 'bus station/bus stations'),
  stop: k(`остановк${w}|остановок|аялдама${w}|(?:bus|tram)\\s+stops?`, [l('transit', 'bus_stop', 'tram_stop')], 'остановка/остановок', 'аялдама', 'stop/stops', FOOT),
  railway: k(`(?:жд|ж/д|железнодорожн${w})\\s+(?:вокзал|станци)${w}|вокзал${w}|теміржол\\s+(?:вокзал|станция|бекет)${w}|(?:train|railway)\\s+stations?`, [l('stations', 'railway_station')], 'вокзал или станция/вокзалов и станций', 'теміржол станциясы', 'railway station/railway stations'),
  airport: k(`аэропорт${w}|әуежай${w}|airports?`, [l('stations', 'airport')], 'аэропорт или аэродром/аэропортов и аэродромов', 'әуежай', 'airport or airfield/airports and airfields'),
  gym: k(`фитнес${w}(?:[\\s-]*(?:клуб|зал|центр)${w})?|тренажёр${w}(?:\\s+зал${w})?|тренажер${w}(?:\\s+зал${w})?|спортзал${w}|gyms?|fitness(?:\\s+(?:club|cent(?:er|re))s?)?`, [l('sport', 'fitness', 'sports_centre')], 'фитнес или спортзал/фитнес-клубов и спортзалов', 'фитнес не спортзал', 'gym/gyms'),
  pool: k(`бассейн${w}|аквапарк${w}|хауыз${w}|(?:swimming\\s+)?pools?|water\\s*parks?`, [l('sport', 'swimming')], 'бассейн/бассейнов', 'бассейн', 'swimming pool/swimming pools'),
  sauna: k(`саун${w}|бан(?:я|и|ю|ь|ями)|монша${w}|saunas?|bathhouses?`, [l('sport', 'sauna')], 'баня или сауна/бань и саун', 'монша', 'sauna/saunas'),
  stadium: k(`стадион${w}|stadiums?`, [l('sport', 'stadium')], 'стадион/стадионов', 'стадион', 'stadium/stadiums'),
  playground: k(`детск${w}\\s+площадк${w}|ойын\\s+алаң${w}|playgrounds?`, [l('parks', 'playground')], 'детская площадка/детских площадок', 'балалар алаңы', 'playground/playgrounds', FOOT),
  reserve: k(`заповедник${w}|нацпарк${w}|национальн${w}\\s+парк${w}|қорық${w}|ұлттық\\s+(?:парк|саябақ)${w}|(?:nature\\s+reserve|national\\s+park)s?`, [l('parks', 'nature_reserve')], 'заповедник или нацпарк/заповедников и нацпарков', 'қорық не ұлттық саябақ', 'reserve or national park/reserves and national parks'),
  park: k(`парк(?:и|а|у|ов|е|ом|ами|ах)?|сквер${w}|саябақ${w}|саябак${w}|parks?`, [l('parks', 'park', 'garden')], 'парк/парков', 'саябақ', 'park/parks'),
  beach: k(`пляж${w}|жағажай${w}|beach(?:es)?`, [l('parks', 'beach')], 'пляж/пляжей', 'жағажай', 'beach/beaches'),
  museum: k(`музе[йяюеи]${w}|галере[яиюй]${w}|мұражай${w}|museums?|(?:art\\s+)?galler(?:y|ies)`, [l('tourism', 'museum')], 'музей/музеев', 'мұражай', 'museum/museums'),
  theatre: k(`кинотеатр${w}|кино|театр${w}|кинотеатр${w}|cinemas?|movie\\s+theat(?:er|re)s?|theat(?:er|re)s?`, [l('tourism', 'theatre')], 'театр или кинотеатр/театров и кинотеатров', 'театр не кинотеатр', 'theatre or cinema/theatres and cinemas'),
  zoo: k(`зоопарк${w}|парк${w}\\s+развлечени${w}|аттракцион${w}|хайуанаттар\\s+(?:парк|саябақ|бағы)${w}|zoos?|(?:theme|amusement)\\s+parks?`, [l('tourism', 'amusement')], 'зоопарк или парк развлечений/зоопарков и парков развлечений', 'хайуанаттар не ойын-сауық саябағы', 'zoo or theme park/zoos and theme parks'),
  monument: k(`памятник${w}|мемориал${w}|ескерткіш${w}|monuments?|memorials?`, [l('tourism', 'monument')], 'памятник/памятников', 'ескерткіш', 'monument/monuments', FOOT),
  viewpoint: k(`смотров${w}(?:\\s+площадк${w})?|шолу\\s+алаң${w}|viewpoints?|lookouts?`, [l('tourism', 'viewpoint')], 'смотровая площадка/смотровых площадок', 'шолу алаңы', 'viewpoint/viewpoints', { aside: 3000 }),
  sight: k(`достопримечательност${w}|интересн${w}\\s+мест${w}|көрікті\\s+жер${w}|(?:tourist\\s+)?attractions?|sights?`, [l('tourism', 'attraction', 'historic', 'museum', 'monument', 'viewpoint', 'theatre', 'natural_sight')], 'достопримечательность/достопримечательностей', 'көрікті жер', 'sight/sights', { aside: 3000 }),
  waterfall: k(`водопад${w}|родник${w}|пещер${w}|сарқырама${w}|үңгір${w}|waterfalls?|caves?|springs?`, [l('tourism', 'natural_sight')], 'водопад, родник или пещера/водопадов, родников и пещер', 'сарқырама, бұлақ не үңгір', 'waterfall, spring or cave/waterfalls, springs and caves', { aside: 3000 }),
  reservoir: k(`водохранилищ${w}|су\\s+қойма${w}|reservoirs?`, [l('water', 'reservoir')], 'водохранилище/водохранилищ', 'су қоймасы', 'reservoir/reservoirs'),
  lake: k(`оз[её]р(?!н)${w}|пруд${w}|көл(?!ік|ем|ең)(?:дер|і|дің|ге|де)?${w}|lakes?|ponds?`, [l('water', 'lake')], 'озеро/озёр', 'көл', 'lake/lakes'),
  river: k(`рек(?:а|и|у|е|ой)|өзен${w}|rivers?`, [l('water', 'river')], 'река/рек', 'өзен', 'river/rivers'),
  forest: k(`лес(?:а|у|ом|ов|ной)?|орман${w}|forests?|woods?`, [l('forest', 'wood')], 'лес/лесов', 'орман', 'forest/forests'),
} as const satisfies Record<string, NearKind>;
export type NearId = keyof typeof NEAR;
/** "What is open now", "what is around": of everything that people go to. */
export const PLACES: readonly NearId[] = ['food', 'grocery', 'pharmacy', 'bank', 'atm', 'mall', 'gym', 'theatre'];
/** One card "around me", a line for each. */
export const ROUND: readonly NearId[] = ['food', 'grocery', 'pharmacy', 'stop', 'atm', 'fuel', 'clinic', 'school', 'park', 'sight'];
const joined = (a: NearKind, b: NearKind): NearKind => {
  const both = (x: Record<Language, string>, y: Record<Language, string>) => ({ ru: `${x.ru} и ${y.ru}`, kk: `${x.kk} және ${y.kk}`, en: `${x.en} and ${y.en}` });
  return { words: `${a.words}|${b.words}`, layers: [...a.layers, ...b.layers], one: both(a.one, b.one), many: both(a.many, b.many), aside: a.aside && b.aside && Math.max(a.aside, b.aside), foot: a.foot && b.foot };
};
/** "hospital+clinic" are both at once. */
export const kindOf = (id: NearId): NearKind => NEAR[id] ?? id.split('+').map((x) => NEAR[x as NearId]).reduce(joined);
export const together = (a: NearId, b: NearId) => `${a}+${b}` as NearId;
