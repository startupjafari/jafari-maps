import type { Language } from '@jafari/maps';
import { capitalByCode } from './capitals';
import { citiesOf } from './cities';
import type { Spotted } from './names';
import { SUMMITS } from './summits';

/* Places that are asked for by their kind: "the capitals of Africa", "the largest cities of China". What is well known needs no model. */

/** Of a part of the world a handful, the best known first; a show has six stops at most. */
const CAPITALS: readonly [RegExp, string][] = [
  [/centr\S* asia|центральн\S* ази|средн\S* ази|орталық азия|орта азия/, 'KZ KG UZ TJ TM'],
  [/southeast\S* asia|south-east asia|юго-восточн\S* ази|оңтүстік-шығыс азия/, 'TH VN ID MY PH SG'],
  [/middle east|gulf|ближн\S* восток|залив|таяу шығыс|парсы/, 'SA AE QA KW BH OM'],
  [/scandinavia|nordic|скандинав|северн\S* европ|солтүстік еуропа/, 'NO SE DK FI IS'],
  [/baltic|балти|прибалти/, 'EE LV LT'],
  [/balkan|балкан|балқан/, 'RS BG GR AL BA MK'],
  [/caucas|кавказ/, 'GE AM AZ'],
  [/turkic|тюркск|түркі/, 'KZ TR UZ KG TM AZ'],
  [/central america|центральн\S* америк|орталық америка/, 'GT HN SV NI CR PA'],
  [/south america|latin america|южн\S* америк|латинск\S* америк|оңтүстік америка|латын америка/, 'AR BR CL PE CO EC'],
  [/north america|северн\S* америк|солтүстік америка/, 'CA US MX CU'],
  [/west\S* europe|западн\S* европ|батыс еуропа/, 'GB FR DE NL BE CH'],
  [/east\S* europe|восточн\S* европ|шығыс еуропа/, 'PL CZ HU RO UA BY'],
  [/europe|европ|еуроп/, 'GB FR DE ES IT AT'],
  [/africa|африк/, 'EG MA GH KE ET ZA'],
  [/(?<![а-яa-zё])asia|(?<![а-яё])ази|азия/, 'KZ CN JP KR IN TH'],
  [/oceania|океани/, 'AU NZ FJ PG'],
  [/world|мир|әлем|дүние/, 'GB US CN JP FR EG'],
];
const VOLCANOES: Record<Language, string[]> = { ru: ['Этна', 'Везувий', 'Фудзи', 'Килауэа', 'Попокатепетль'], kk: ['Этна', 'Везувий', 'Фудзи', 'Килауэа', 'Попокатепетль'], en: ['Etna', 'Vesuvius', 'Fuji', 'Kilauea', 'Popocatepetl'] };

/** The largest cities of a continent by how many live there. */
const LARGE = {
  europe: ['TUR Istanbul', 'RUS Moscow', 'GBR London', 'RUS Saint Petersburg', 'DEU Berlin', 'ESP Madrid'],
  africa: ['EGY Cairo', 'NGA Lagos', 'COD Kinshasa', 'AGO Luanda', 'SDN Khartoum'],
  asia: ['JPN Tokyo', 'IND Delhi', 'CHN Shanghai', 'BGD Dhaka', 'CHN Beijing', 'IND Mumbai'],
  north: ['MEX Mexico City', 'USA New York', 'USA Los Angeles', 'CAN Toronto', 'USA Chicago'],
  south: ['BRA São Paulo', 'ARG Buenos Aires', 'BRA Rio de Janeiro', 'COL Bogotá', 'PER Lima'],
} as const;

const CAPITAL = /столиц(?:ы|ам|ах|ами)?(?![а-яё])|астаналар|бас қала|(?<![a-z])capitals(?![a-z])/;
const CITIES = /(?:город(?:а|ам|ов|ами|ах)|мегаполис\S*)(?![а-яё])|қалалар|(?<![a-z])cities(?![a-z])/;
const PEAKS = /(?:сам\S* высок\S*|высочайш\S*|велик\S*) (?:гор|вершин)|(?:ең )?биік (?:таулар|шыңдар)|(?:highest|tallest|great\S*) (?:mountains|peaks|summits)/;

/** Names of what a kind stands for; `null`: it is not known here. */
export function placesOf(low: string, spotted: readonly Spotted[], lang: Language): { names: string[]; topic: 'volcanoes' | null } | null {
  const of = spotted.length === 1 ? spotted[0]!.of : null;
  if (spotted.length > 1) return null;
  if (CAPITAL.test(low) && (of?.is !== 'land' || /(?:central|south|north|latin) america|(?:центр|южн|северн|латин)\S* америк/.test(low))) {
    const codes = CAPITALS.find(([r]) => r.test(low))?.[1];
    const names = codes?.split(' ').flatMap((c) => capitalByCode(c, lang) ?? []) ?? [];
    return names.length > 1 ? { names, topic: null } : null;
  }
  if (CITIES.test(low) && (!of || of.is === 'continent') && /ірі|үлкен|крупн|больш|главн|известн|знаменит|biggest|largest|great|famous|major|main/.test(low)) {
    const part = /европ|еуроп|europe/.test(low) ? 'europe' : /африк|africa/.test(low) ? 'africa' : /ази|asia/.test(low) ? 'asia' : /(северн|солтүстік|north).*(америк|america)/.test(low) ? 'north' : /(южн|оңтүстік|south|latin|латин).*(америк|america)/.test(low) ? 'south' : null;
    const names = part ? LARGE[part].flatMap((n) => citiesOf(n.slice(0, 3)).find((c) => c.names.en === n.slice(4))?.names[lang] ?? []) : [];
    if (names.length > 1) return { names, topic: null };
  }
  if (CITIES.test(low) && of?.is === 'land') {
    const three = THREE(of.code!);
    const names = three ? citiesOf(three).slice(0, 5).map((c) => c.names[lang]) : [];
    return names.length > 1 ? { names, topic: null } : null;
  }
  if (!spotted.length && /(?:велик\S*|известн\S*|знаменит\S*|крупнейш\S*|главн\S*|ұлы|әйгілі|үлкен|great\S*|famous|biggest|largest|best)\s+(?:вулкан|жанартау|volcano)/.test(low)) return { names: VOLCANOES[lang], topic: 'volcanoes' };
  if (!spotted.length && PEAKS.test(low)) return { names: SUMMITS.filter((s) => s.of.includes('world')).map((s) => s.names[lang]), topic: null };
  return null;
}
/** The largest cities stand in the table of cities, under three letters. */
const LETTERS = 'KZ KAZ RU RUS CN CHN IN IND US USA CA CAN JP JPN AU AUS BR BRA TR TUR DE DEU FR FRA GB GBR IT ITA ES ESP KG KGZ UZ UZB TJ TJK TM TKM UA UKR KR KOR IR IRN PK PAK ID IDN MX MEX AR ARG ZA ZAF EG EGY SA SAU AE ARE GE GEO PL POL CH CHE NO NOR VN VNM NZ NZL NG NGA';
const THREE = (two: string) => new RegExp(`(?:^| )${two} (\\w{3})`).exec(LETTERS)?.[1] ?? null;
