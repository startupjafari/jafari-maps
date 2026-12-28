import type { Language, LngLat } from '@jafari/maps';

/** Large cities, so that "the coldest" can be asked at all: where they are and what they are called. Every number about them comes from the data. */
export interface City {
  /** ISO 3166-1 alpha-3, as in the statistics of the world. */
  land: string;
  names: Record<Language, string>;
  at: LngLat;
}

/** Country, then `ru/kk/en lon lat`; an empty Kazakh name is the same as the Russian one. In Kazakhstan these are all its regional centres. */
const TABLE = `
KAZ Алматы//Almaty 76.95 43.24;Астана//Astana 71.43 51.13;Шымкент//Shymkent 69.6 42.32;Актобе/Ақтөбе/Aktobe 57.17 50.28;Караганда/Қарағанды/Karaganda 73.1 49.82;Тараз//Taraz 71.37 42.9;Павлодар//Pavlodar 76.95 52.29;Усть-Каменогорск/Өскемен/Oskemen 82.61 49.95;Семей//Semey 80.25 50.41;Атырау//Atyrau 51.92 47.11;Кызылорда/Қызылорда/Kyzylorda 65.51 44.85;Костанай/Қостанай/Kostanay 63.62 53.21;Уральск/Орал/Oral 51.37 51.23;Петропавловск/Петропавл/Petropavl 69.15 54.87;Актау/Ақтау/Aktau 51.17 43.65;Туркестан/Түркістан/Turkistan 68.25 43.3;Кокшетау/Көкшетау/Kokshetau 69.39 53.28;Талдыкорган/Талдықорған/Taldykorgan 78.37 45.02;Конаев/Қонаев/Konaev 77.08 43.87;Жезказган/Жезқазған/Zhezkazgan 67.71 47.78
RUS Москва/Мәскеу/Moscow 37.62 55.75;Санкт-Петербург//Saint Petersburg 30.32 59.94;Новосибирск//Novosibirsk 82.92 55.03;Екатеринбург//Yekaterinburg 60.61 56.84;Казань/Қазан/Kazan 49.11 55.8;Красноярск//Krasnoyarsk 92.87 56.01;Челябинск//Chelyabinsk 61.4 55.16;Омск/Омбы/Omsk 73.37 54.99;Самара//Samara 50.15 53.2;Уфа//Ufa 55.97 54.74;Ростов-на-Дону//Rostov-on-Don 39.72 47.24;Краснодар//Krasnodar 38.98 45.04;Волгоград//Volgograd 44.52 48.71;Иркутск//Irkutsk 104.28 52.29;Хабаровск//Khabarovsk 135.07 48.48;Владивосток//Vladivostok 131.89 43.12;Якутск//Yakutsk 129.73 62.03;Мурманск//Murmansk 33.08 68.97;Норильск//Norilsk 88.2 69.35;Сочи//Sochi 39.72 43.59
CHN Шанхай//Shanghai 121.47 31.23;Пекин/Бейжің/Beijing 116.4 39.9;Чунцин//Chongqing 106.55 29.56;Гуанчжоу//Guangzhou 113.26 23.13;Шэньчжэнь//Shenzhen 114.06 22.54;Чэнду//Chengdu 104.07 30.57;Ухань//Wuhan 114.3 30.59;Сиань//Xi'an 108.94 34.34;Харбин//Harbin 126.53 45.8;Урумчи/Үрімші/Urumqi 87.62 43.83;Лхаса//Lhasa 91.11 29.65;Куньмин//Kunming 102.83 24.88
IND Дели//Delhi 77.21 28.61;Мумбаи//Mumbai 72.88 19.08;Бангалор//Bengaluru 77.59 12.97;Хайдарабад//Hyderabad 78.47 17.39;Ченнаи//Chennai 80.27 13.08;Калькутта//Kolkata 88.36 22.57;Джайпур//Jaipur 75.79 26.91;Сринагар//Srinagar 74.8 34.08
USA Нью-Йорк//New York 285.99 40.71;Лос-Анджелес//Los Angeles 241.76 34.05;Чикаго//Chicago 272.37 41.88;Хьюстон//Houston 264.63 29.76;Финикс//Phoenix 247.93 33.45;Майами//Miami 279.81 25.76;Вашингтон//Washington 282.96 38.91;Бостон//Boston 288.94 42.36;Сан-Франциско//San Francisco 237.58 37.77;Сиэтл//Seattle 237.67 47.61;Денвер//Denver 255.01 39.74;Миннеаполис//Minneapolis 266.73 44.98;Анкоридж//Anchorage 210.1 61.22;Гонолулу//Honolulu 202.14 21.31
CAN Торонто//Toronto 280.62 43.65;Монреаль//Montreal 286.43 45.5;Ванкувер//Vancouver 236.88 49.28;Калгари//Calgary 245.93 51.05;Оттава//Ottawa 284.3 45.42;Виннипег//Winnipeg 262.86 49.9;Йеллоунайф//Yellowknife 245.63 62.45
JPN Токио//Tokyo 139.76 35.68;Осака//Osaka 135.5 34.69;Нагоя//Nagoya 136.91 35.18;Саппоро//Sapporo 141.35 43.06;Фукуока//Fukuoka 130.4 33.59;Хиросима//Hiroshima 132.46 34.39;Наха//Naha 127.68 26.21
AUS Сидней//Sydney 151.21 -33.87;Мельбурн//Melbourne 144.96 -37.81;Брисбен//Brisbane 153.03 -27.47;Перт//Perth 115.86 -31.95;Аделаида//Adelaide 138.6 -34.93;Дарвин//Darwin 130.84 -12.46;Канберра//Canberra 149.13 -35.28;Хобарт//Hobart 147.33 -42.88
BRA Сан-Паулу//São Paulo 313.37 -23.55;Рио-де-Жанейро//Rio de Janeiro 316.8 -22.91;Бразилиа//Brasília 312.11 -15.79;Сальвадор//Salvador 321.49 -12.97;Манаус//Manaus 299.98 -3.12;Порту-Алегри//Porto Alegre 308.77 -30.03
TUR Стамбул/Ыстанбұл/Istanbul 28.98 41.01;Анкара//Ankara 32.85 39.93;Измир/Ізмір/Izmir 27.14 38.42;Анталья//Antalya 30.71 36.9;Эрзурум//Erzurum 41.27 39.9;Диярбакыр//Diyarbakır 40.23 37.91
DEU Берлин//Berlin 13.4 52.52;Гамбург//Hamburg 9.99 53.55;Мюнхен//Munich 11.58 48.14;Кёльн//Cologne 6.96 50.94;Франкфурт-на-Майне//Frankfurt 8.68 50.11;Дрезден//Dresden 13.74 51.05
FRA Париж//Paris 2.35 48.86;Марсель//Marseille 5.37 43.3;Лион//Lyon 4.84 45.76;Бордо//Bordeaux -0.58 44.84;Страсбург//Strasbourg 7.75 48.57;Лилль//Lille 3.06 50.63
GBR Лондон//London -0.13 51.51;Манчестер//Manchester -2.24 53.48;Эдинбург//Edinburgh -3.19 55.95;Кардифф//Cardiff -3.18 51.48;Белфаст//Belfast -5.93 54.6
ITA Рим//Rome 12.48 41.89;Милан//Milan 9.19 45.46;Неаполь//Naples 14.25 40.85;Турин//Turin 7.69 45.07;Палермо//Palermo 13.36 38.12;Венеция//Venice 12.34 45.44
ESP Мадрид//Madrid -3.7 40.42;Барселона//Barcelona 2.17 41.38;Севилья//Seville -5.98 37.39;Валенсия//Valencia -0.38 39.47;Бильбао//Bilbao -2.93 43.26
KGZ Бишкек/Бішкек/Bishkek 74.61 42.87;Ош//Osh 72.8 40.53;Каракол/Қаракөл/Karakol 78.39 42.49;Нарын//Naryn 75.99 41.43
UZB Ташкент//Tashkent 69.28 41.31;Самарканд/Самарқанд/Samarkand 66.96 39.65;Бухара/Бұхара/Bukhara 64.42 39.77;Нукус/Нөкіс/Nukus 59.61 42.46;Фергана/Ферғана/Fergana 71.78 40.39
TJK Душанбе//Dushanbe 68.78 38.56;Худжанд//Khujand 69.62 40.28;Хорог//Khorog 71.55 37.49
TKM Ашхабад//Ashgabat 58.38 37.95;Туркменабад//Turkmenabat 63.58 39.07;Туркменбаши//Turkmenbashi 52.97 40.02
UKR Киев//Kyiv 30.52 50.45;Харьков//Kharkiv 36.23 49.99;Одесса//Odesa 30.73 46.48;Львов//Lviv 24.03 49.84
KOR Сеул//Seoul 126.98 37.57;Пусан//Busan 129.08 35.18;Тэгу//Daegu 128.6 35.87
IRN Тегеран//Tehran 51.39 35.69;Мешхед//Mashhad 59.6 36.3;Исфахан//Isfahan 51.67 32.65;Тебриз//Tabriz 46.29 38.08
PAK Карачи//Karachi 67.01 24.86;Лахор//Lahore 74.34 31.55;Исламабад//Islamabad 73.05 33.69
IDN Джакарта//Jakarta 106.83 -6.18;Сурабая//Surabaya 112.75 -7.26;Медан//Medan 98.67 3.59
MEX Мехико//Mexico City 260.87 19.43;Гвадалахара//Guadalajara 256.65 20.67;Монтеррей//Monterrey 259.69 25.67
ARG Буэнос-Айрес//Buenos Aires 301.62 -34.6;Кордова//Córdoba 295.82 -31.42;Ушуая//Ushuaia 291.7 -54.8
ZAF Йоханнесбург//Johannesburg 28.05 -26.2;Кейптаун//Cape Town 18.42 -33.92;Дурбан//Durban 31.02 -29.86
EGY Каир//Cairo 31.24 30.04;Александрия//Alexandria 29.92 31.2;Асуан//Aswan 32.9 24.09
SAU Эр-Рияд//Riyadh 46.68 24.71;Джидда//Jeddah 39.17 21.49;Мекка/Мекке/Mecca 39.83 21.42
MNG Улан-Батор/Ұланбатыр/Ulaanbaatar 106.92 47.92
ARE Дубай//Dubai 55.27 25.2;Абу-Даби//Abu Dhabi 54.37 24.45
AZE Баку//Baku 49.87 40.41
GEO Тбилиси//Tbilisi 44.8 41.7;Батуми//Batumi 41.64 41.65
ARM Ереван//Yerevan 44.51 40.18
BLR Минск//Minsk 27.56 53.9
POL Варшава//Warsaw 21.01 52.23;Краков//Kraków 19.94 50.06
CZE Прага//Prague 14.44 50.08
AUT Вена//Vienna 16.37 48.21
CHE Цюрих//Zurich 8.54 47.38;Женева//Geneva 6.14 46.2
NLD Амстердам//Amsterdam 4.9 52.37
BEL Брюссель//Brussels 4.35 50.85
PRT Лиссабон//Lisbon -9.14 38.71
GRC Афины//Athens 23.73 37.98
SRB Белград//Belgrade 20.46 44.81
HUN Будапешт//Budapest 19.04 47.5
ROU Бухарест//Bucharest 26.1 44.43
BGR София//Sofia 23.32 42.7
SWE Стокгольм//Stockholm 18.07 59.33
NOR Осло//Oslo 10.75 59.91;Тромсё//Tromsø 18.96 69.65
FIN Хельсинки//Helsinki 24.94 60.17
DNK Копенгаген//Copenhagen 12.57 55.68
ISL Рейкьявик//Reykjavík -21.94 64.15
IRL Дублин//Dublin -6.26 53.35
LVA Рига//Riga 24.11 56.95
LTU Вильнюс//Vilnius 25.28 54.69
EST Таллин//Tallinn 24.75 59.44
ISR Иерусалим//Jerusalem 35.21 31.77
IRQ Багдад/Бағдат/Baghdad 44.37 33.31
QAT Доха//Doha 51.53 25.29
KWT Эль-Кувейт//Kuwait City 47.98 29.38
AFG Кабул/Кабул/Kabul 69.18 34.53
NPL Катманду//Kathmandu 85.32 27.71
BGD Дакка//Dhaka 90.41 23.81
LKA Коломбо//Colombo 79.86 6.93
THA Бангкок//Bangkok 100.5 13.75
VNM Ханой//Hanoi 105.85 21.03;Хошимин//Ho Chi Minh City 106.7 10.78
MYS Куала-Лумпур//Kuala Lumpur 101.69 3.14
SGP Сингапур//Singapore 103.82 1.35
PHL Манила//Manila 120.98 14.6
PRK Пхеньян//Pyongyang 125.75 39.03
NZL Окленд//Auckland 174.76 -36.85;Веллингтон//Wellington 174.78 -41.29
NGA Лагос//Lagos 3.38 6.52;Абуджа//Abuja 7.49 9.06
KEN Найроби//Nairobi 36.82 -1.29
ETH Аддис-Абеба//Addis Ababa 38.76 9.03
COD Киншаса//Kinshasa 15.31 -4.32
DZA Алжир//Algiers 3.06 36.75
MAR Касабланка//Casablanca -7.59 33.57
SDN Хартум//Khartoum 32.56 15.5
SEN Дакар//Dakar -17.45 14.69
AGO Луанда//Luanda 13.23 -8.84
CHL Сантьяго//Santiago 289.35 -33.45
PER Лима//Lima 282.96 -12.05
COL Богота//Bogotá 285.93 4.71
VEN Каракас//Caracas 293.1 10.49
CUB Гавана//Havana 277.64 23.13
GRL Нуук//Nuuk 308.28 64.18`;

export const CITIES: readonly City[] = TABLE.trim()
  .split('\n')
  .flatMap((line) =>
    line
      .slice(4)
      .split(';')
      .map((c): City => {
        const [, names, lon, lat] = /^(.*) (-?[\d.]+) (-?[\d.]+)$/.exec(c)!;
        const [ru, kk, en] = names!.split('/') as [string, string, string];
        const x = Number(lon);
        return { land: line.slice(0, 3), names: { ru, kk: kk || ru, en }, at: [x > 180 ? +(x - 360).toFixed(2) : x, Number(lat)] };
      }),
  );
export const citiesOf = (land: string) => CITIES.filter((c) => c.land === land);

/** Where to look for the largest city of the world or of a continent: to ask of all 250 at once is more than the server allows one reader. */
export const GIANTS: ReadonlySet<string> = new Set(['Chongqing', 'Guangzhou', 'Shenzhen', 'Shanghai', 'Karachi', 'Beijing', 'Jakarta', 'Bangkok', 'Mumbai', 'Manila', 'Lahore', 'Tehran', 'Seoul', 'Delhi', 'Tokyo', 'Dhaka', 'Saint Petersburg', 'Barcelona', 'Istanbul', 'Madrid', 'Berlin', 'London', 'Moscow', 'Paris', 'Kyiv', 'Rome', 'Johannesburg', 'Alexandria', 'Kinshasa', 'Khartoum', 'Nairobi', 'Luanda', 'Cairo', 'Lagos', 'Guadalajara', 'Mexico City', 'Los Angeles', 'New York', 'Houston', 'Chicago', 'Toronto', 'Rio de Janeiro', 'Buenos Aires', 'São Paulo', 'Santiago', 'Caracas', 'Bogotá', 'Lima', 'Melbourne', 'Auckland', 'Adelaide', 'Brisbane', 'Sydney', 'Perth']);

/** Those of them that can be the largest of the world. */
export const GREATEST: ReadonlySet<string> = new Set(['Shanghai', 'Beijing', 'Guangzhou', 'Shenzhen', 'Delhi', 'Mumbai', 'Tokyo', 'Istanbul', 'Karachi', 'Dhaka', 'Lagos', 'Cairo', 'Jakarta', 'São Paulo', 'Mexico City', 'Moscow', 'Seoul', 'Manila', 'New York', 'Bangkok']);

export type Continent = 'africa' | 'europe' | 'asia' | 'north' | 'south' | 'oceania';
/** As the United Nations divide them. */
const PARTS: Record<Continent, string> = {
  africa: 'DZA AGO BEN BWA BFA BDI CPV CMR CAF TCD COM COG COD CIV DJI EGY GNQ ERI SWZ ETH GAB GMB GHA GIN GNB KEN LSO LBR LBY MDG MWI MLI MRT MUS MAR MOZ NAM NER NGA RWA STP SEN SYC SLE SOM ZAF SSD SDN TZA TGO TUN UGA ZMB ZWE',
  europe: 'ALB AND AUT BLR BEL BIH BGR HRV CZE DNK EST FRO FIN FRA DEU GIB GRC HUN ISL IRL IMN ITA XKX LVA LIE LTU LUX MLT MDA MCO MNE NLD MKD NOR POL PRT ROU RUS SMR SRB SVK SVN ESP SWE CHE UKR GBR CHI',
  asia: 'AFG ARM AZE BHR BGD BTN BRN KHM CHN CYP GEO HKG IND IDN IRN IRQ ISR JPN JOR KAZ KWT KGZ LAO LBN MAC MYS MDV MNG MMR NPL PRK OMN PAK PSE PHL QAT SAU SGP KOR LKA SYR TWN TJK THA TLS TUR TKM ARE UZB VNM YEM',
  north: 'ATG ABW BHS BRB BLZ BMU VGB CAN CYM CRI CUB CUW DMA DOM SLV GRL GRD GTM HTI HND JAM MEX NIC PAN PRI KNA LCA MAF VCT SXM TTO TCA USA VIR',
  south: 'ARG BOL BRA CHL COL ECU GUY PRY PER SUR URY VEN',
  oceania: 'ASM AUS FJI PYF GUM KIR MHL FSM NRU NCL NZL MNP PLW PNG WSM SLB TON TUV VUT',
};
export const isIn = (land: string, part: Continent) => PARTS[part].split(' ').includes(land);
