import type { NanoDict } from '../../i18n/nano';
import { fold } from './names';
import { weakTopic } from './sense';
import { slip } from './slip';

type Topic = keyof NanoDict['topics'];

/** Word beginnings in three languages. The first that fits wins: "дожд" before "погод". */
export const TOPIC_WORDS: readonly [Topic, RegExp][] = [
  ['quakes', /(?<![а-яё])толч(?:ок|к)|землетряс|сейсм|тряс[её]т|(?<![а-яё])(?:за|по)?тряс(?:ло|ёт|ет)|тряхнул|толчк|жер сілкін|жер сілкінді|зілзала|earthquake|quake|seismic|tremor|(?<![a-z])(?:shake|shook|shaking|shaken)(?![a-z])/],
  ['volcanoes', /вулкан|жанартау|volcan|извержен|извергает|атқыла|erupt/],
  ['fires', /пожар|горит|горят|(?<![а-яё])дым|smoke|өрт|жанып жат|fires?(?![a-z])|burn/],
  ['storms', /ураган|тайфун|циклон|дауыл|шторм|hurricane|typhoon|cyclone|(?<![a-z])storms?(?![a-z])/],
  ['floods', /паводк|наводнен|разлив|затопл|затопил|(?:(?<![а-яёәғқңөұүһі])су )?тасқын|flood/],
  ['satellites', /спутник|(?<![а-яё])мкс(?![а-яё])|(?<![а-яёәғқңөұүһі])хғс|серік|satellite|(?<![a-z])iss(?![a-z])|space station/],
  ['launches', /(?:запуск[а-яё]* (?:космическ[а-яё]* )?)?ракет|(?<![а-яё])запуск(?:и|ов)(?![а-яё])|запуск[а-яё]* (?:в космос|спутник)|космодром|зымыран(?:[а-яёәғқңөұүһі]* ұшыр)?|ғарыш айлағ|rocket|launch|spaceport/],
  ['airports', /land a plane|land(?:ing)? (?:my|a) (?:jet|plane)|(?:сесть|посадить|приземлить)\S* (?:на )?самол/],
  ['aircraft', /самол[её]т|авиа|(?<![а-яё])рейс(?!кьявик)|ұшақ|aircraft|(?<![a-z])(?:air)?planes?(?![a-z])|flights/],
  ['airports', /аэропорт|әуежай|airport/],
  ['heritage', /юнеско|наследи|мұра|unesco|heritage/],
  ['glaciers', /ледник|мұздық|glacier/],
  ['power', /электростанц|(?:атомн|тепло)\S* станц|(?<![а-яё])(?:аэс|гэс|тэц|тэс)(?![а-яё])|(?<![а-яёәғқңөұүһі])(?:су|жел|күн|жылу|атом) электр|электр станция|(?:power|nuclear|hydro|solar) (?:power )?(?:plant|station)/],
  ['night', /light pollution|светов\S* загрязн|ночн\S* огн|свет\S* ночью|ночью (?:\S+ )?свет|түнде (?:\S+ )?жарқыра|огн\S* ноч|түнгі (?:шам|жарық)|night[- ]?lights?|city lights|(?<![a-z])look\S* like at night/],
  ['cameras', /(?<![а-яё])(?:веб-?)?камер(?!ун)|camera|(?<![a-z])(?:web|live )?cams?(?![a-z])/],
  ['population', /насел[её]н|(?<![а-яё])жител|люд\S* жив|жив[её]т люд|халық|халқ|тұрғын|народ[уа]?(?![а-яё])|population|people live|inhabitants/],
  ['air', /(?<!с )воздух|(?<![а-яё])смог(?![а-яё])|дышат|дышит|дышать|ауа сапас|түтін|(?<![а-яёәғқңөұүһі])ауасы|ауа (?:таза|лас)|air quality|(?<!(?:from the|by|in the) |[a-z])air(?![a-z])|smog|pollut|breath/],
  ['rain', /дожд|осадк|(?<![а-яё])(?:ливн|ливен)|жауын|жаңбыр|(?<![a-z])rain(?!ier)|precipitation/],
  ['snow', /снег|снеж|қар(?![а-яёәғқңөұүһі])|snow/],
  ['wind', /ветер|ветр|жел(?:і|ді)?(?![а-яёәғқңөұүһі])|(?<![a-z])wind(?!ow|hoek)/],
  ['clouds', /облач|облак|(?<![а-яё])тучи|бұлт|cloud/],
  ['temperature', /температур|градус|(?<![a-z])degrees|жара(?![а-яё])|(?<![а-яё])теплынь|потепле|похолод|прохладн|(?<![а-яё])жарк|(?<![а-яё])жарч|мороз|теплее|тепло(?![а-яё])|холодн|(?<![а-яё])ыстық|(?<![а-яё])ысты|(?<![а-яё])суық|(?<![а-яё])суығ|(?<![а-яё])жылырақ|temperature|(?<![a-z])(?:hot|cold|warm)(?:t?e(?:r|st))?(?![a-z])/],
  ['weather', /погод|ауа ?райы|weather|forecast/],
];
/** Whole words of topics to recognize a slip of the finger by. */
const TOPIC_SPELLED: readonly [Topic, string][] = (
  [
    ['quakes', 'землетрясение землетрясения землетрясений earthquake earthquakes сілкінісі'], ['volcanoes', 'вулканы вулканов volcano volcanoes жанартаулар'], ['fires', 'пожары пожаров wildfires'],
    ['storms', 'ураганы ураганов hurricane hurricanes typhoon'], ['floods', 'наводнение наводнения паводки flooding'], ['satellites', 'спутники спутников satellites спутниктер'], ['aircraft', 'самолеты самолетов самолёты aircraft ұшақтар'],
    ['airports', 'аэропорты аэропорт airports'], ['glaciers', 'ледники ледников glaciers'], ['population', 'население населения population'], ['temperature', 'температура температуру temperature'], ['weather', 'погода погоду погоды weather forecast'],
  ] as const
).flatMap(([t, all]) => all.split(' ').map((w) => [t, w] as [Topic, string]));

export const slipped = (text: string) => {
  for (const word of text.toLowerCase().match(/[\p{L}]{6,}/gu) ?? []) {
    const hit = TOPIC_SPELLED.find(([, w]) => slip(word.replace(/ё/g, 'е'), w));
    if (hit) return { topic: hit[0], word };
  }
  return null;
};

export const topicOf = (text: string): Topic | null => TOPIC_WORDS.find(([, r]) => r.test(text.toLowerCase()))?.[0] ?? weakTopic(fold(text)) ?? slipped(text)?.topic ?? null;
/** Told by its own name, and not by "will it pour". */
export const plainTopic = (text: string): Topic | null => TOPIC_WORDS.find(([, r]) => r.test(text.toLowerCase()))?.[0] ?? null;
