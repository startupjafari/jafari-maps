import type { Language } from '@jafari/maps';

/** Capitals of countries by the code of the country, in Russian and in English: a small model takes the largest city for one. */
const CAPITALS =
  'AE Абу-Даби/Abu Dhabi|AF Кабул/Kabul|AL Тирана/Tirana|AM Ереван/Yerevan|AO Луанда/Luanda|AR Буэнос-Айрес/Buenos Aires|AT Вена/Vienna|AU Канберра/Canberra|AZ Баку/Baku|BA Сараево/Sarajevo|BD Дакка/Dhaka|BE Брюссель/Brussels|BF Уагадугу/Ouagadougou|BG София/Sofia|BH Манама/Manama|BI Гитега/Gitega|BN Бандар-Сери-Бегаван/Bandar Seri Begawan|BO Сукре/Sucre|BR Бразилиа/Brasília|BT Тхимпху/Thimphu|BW Габороне/Gaborone|BY Минск/Minsk|CA Оттава/Ottawa|CD Киншаса/Kinshasa|CF Банги/Bangui|CG Браззавиль/Brazzaville|CH Берн/Bern|CI Ямусукро/Yamoussoukro|CL Сантьяго/Santiago|CM Яунде/Yaoundé|CN Пекин/Beijing|CO Богота/Bogotá|CR Сан-Хосе/San José|CU Гавана/Havana|CY Никосия/Nicosia|CZ Прага/Prague|DE Берлин/Berlin|DJ Джибути/Djibouti|DK Копенгаген/Copenhagen|DO Санто-Доминго/Santo Domingo|DZ Алжир/Algiers|EC Кито/Quito|EE Таллин/Tallinn|EG Каир/Cairo|ER Асмэра/Asmara|ES Мадрид/Madrid|ET Аддис-Абеба/Addis Ababa|FI Хельсинки/Helsinki|FJ Сува/Suva|FR Париж/Paris|GA Либревиль/Libreville|GB Лондон/London|GE Тбилиси/Tbilisi|GH Аккра/Accra|GL Нуук/Nuuk|GM Банжул/Banjul|GN Конакри/Conakry|GR Афины/Athens|GT Гватемала/Guatemala City|GY Джорджтаун/Georgetown|HN Тегусигальпа/Tegucigalpa|HR Загреб/Zagreb|HT Порт-о-Пренс/Port-au-Prince|HU Будапешт/Budapest|ID Джакарта/Jakarta|IE Дублин/Dublin|IN Нью-Дели/New Delhi|IQ Багдад/Baghdad|IR Тегеран/Tehran|IS Рейкьявик/Reykjavik|IT Рим/Rome|JM Кингстон/Kingston|JO Амман/Amman|JP Токио/Tokyo|KE Найроби/Nairobi|KG Бишкек/Bishkek|KH Пномпень/Phnom Penh|KP Пхеньян/Pyongyang|KR Сеул/Seoul|KW Эль-Кувейт/Kuwait City|KZ Астана/Astana|LA Вьентьян/Vientiane|LB Бейрут/Beirut|LK Шри-Джаяварденепура-Котте/Sri Jayawardenepura Kotte|LR Монровия/Monrovia|LS Масеру/Maseru|LT Вильнюс/Vilnius|LU Люксембург/Luxembourg|LV Рига/Riga|LY Триполи/Tripoli|MA Рабат/Rabat|MD Кишинёв/Chișinău|ME Подгорица/Podgorica|MG Антананариву/Antananarivo|MK Скопье/Skopje|ML Бамако/Bamako|MM Нейпьидо/Naypyidaw|MN Улан-Батор/Ulaanbaatar|MR Нуакшот/Nouakchott|MT Валлетта/Valletta|MV Мале/Malé|MW Лилонгве/Lilongwe|MX Мехико/Mexico City|MY Куала-Лумпур/Kuala Lumpur|MZ Мапуту/Maputo|NA Виндхук/Windhoek|NE Ниамей/Niamey|NG Абуджа/Abuja|NI Манагуа/Managua|NL Амстердам/Amsterdam|NO Осло/Oslo|NP Катманду/Kathmandu|NZ Веллингтон/Wellington|OM Маскат/Muscat|PA Панама/Panama City|PE Лима/Lima|PG Порт-Морсби/Port Moresby|PH Манила/Manila|PK Исламабад/Islamabad|PL Варшава/Warsaw|PT Лиссабон/Lisbon|PY Асунсьон/Asunción|QA Доха/Doha|RO Бухарест/Bucharest|RS Белград/Belgrade|RU Москва/Moscow|RW Кигали/Kigali|SA Эр-Рияд/Riyadh|SD Хартум/Khartoum|SE Стокгольм/Stockholm|SG Сингапур/Singapore|SI Любляна/Ljubljana|SK Братислава/Bratislava|SL Фритаун/Freetown|SN Дакар/Dakar|SO Могадишо/Mogadishu|SR Парамарибо/Paramaribo|SS Джуба/Juba|SV Сан-Сальвадор/San Salvador|SY Дамаск/Damascus|TD Нджамена/N’Djamena|TG Ломе/Lomé|TH Бангкок/Bangkok|TJ Душанбе/Dushanbe|TL Дили/Dili|TM Ашхабад/Ashgabat|TN Тунис/Tunis|TR Анкара/Ankara|TW Тайбэй/Taipei|TZ Додома/Dodoma|UA Киев/Kyiv|UG Кампала/Kampala|US Вашингтон/Washington|UY Монтевидео/Montevideo|UZ Ташкент/Tashkent|VE Каракас/Caracas|VN Ханой/Hanoi|YE Сана/Sanaa|ZA Претория/Pretoria|ZM Лусака/Lusaka|ZW Хараре/Harare';
/** What people call them besides the name of the standard. */
const ALSO: Record<string, string> = { америка: 'US', сша: 'US', usa: 'US', 'united states': 'US', англия: 'GB', великобритания: 'GB', england: 'GB', uk: 'GB', britain: 'GB', корея: 'KR', korea: 'KR', чехия: 'CZ', 'czech republic': 'CZ', голландия: 'NL', holland: 'NL', оаэ: 'AE', uae: 'AE', эмираты: 'AE', киргизия: 'KG', türkiye: 'TR', turkey: 'TR', турция: 'TR', юар: 'ZA', моңғолия: 'MN' };

const all = () => new Map(CAPITALS.split('|').map((x) => [x.slice(0, 2), x.slice(3).split('/')] as const));
export const capitalByCode = (code: string, lang: Language): string | null => all().get(code)?.[lang === 'en' ? 1 : 0] ?? null;

let codes: Map<string, string> | null = null;
/** The capital of a country by its name in any of the three languages. */
export function capitalOf(names: readonly string[], lang: Language): string | null {
  const known = all();
  codes ??= new Map([
    ...(['ru', 'kk', 'en'] as const).flatMap((l) => {
      const say = new Intl.DisplayNames([l], { type: 'region' });
      return [...known.keys()].map((c) => [say.of(c)?.toLowerCase() ?? c, c] as const);
    }),
    ...Object.entries(ALSO),
  ]);
  const code = names.map((n) => codes!.get(n.toLowerCase())).find((c) => c);
  return code ? (known.get(code)?.[lang === 'en' ? 1 : 0] ?? null) : null;
}
