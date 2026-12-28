import { topicOf } from './plan';
import { nameIn } from './questions';
import type { Reader } from './turns';

const L = 'а-яёәғқңөұүһіa-z';
/** A time that has passed, or words for its course: without them it is a show of what there is now. */
const PERIOD = new RegExp(
  `(?<![${L}])за (?:(?:последн|прошл|прошедш|эт)\\S+ )?(?:\\d+ |дв[ае] |три |вс[её] )?(?:дн|день|недел|месяц|сутки|время)|(?<![${L}])\\d+[ -]?(?:дн|күн|days?)|(?:соңғы|өткен|бір|\\d+) (?:\\d+ )?(?:күн|апта|ай(?:дағы|да|ы)?(?![${L}]))|(?<![${L}])(?:апта|ай)(?:дағы|лық|да)|(?:over|for|during|in|of) (?:the )?(?:past|last|this) (?:\\S+ )?(?:day|week|month)|(?<![${L}])(?:day|week|month)(?:'s|s)? of|over (?:a|the) (?:week|month)`,
);
const COURSE = /истори|хроник|по дням|по порядку|по времени|во времени|как (?:шл|двига|распростран|происходи|появля|менял|горел)|тарих|күн сайын|ретімен|қалай (?:жүр|қозғал|тара)|timeline|history of|day by day|over time|how (?:did|do|does|have|has) .*(?:mov|spread|happen|go|appear)/;
const PATH = /двига|(?<![а-яё])путь|пути|маршрут|трек|прош[её]л|қозғал|жүр|жол|track|path|mov/;
/** A number, the greatest one, a rule for the future or a paper are asked of others. */
const OTHERS = /сколько|(?<![а-яё])сам(?:ый|ая|ое|ые|ых)(?![а-яё])|топ|отч[её]т|следи|сообщ|предупре|уведом|почему|зачем|что такое|прогноз|опасн|файл|таблиц|қанша|неше|(?<![а-яәғқңөұүһі])ең(?![а-яәғқңөұүһі])|есеп|хабарла|бақыла|неге|қауіп|кесте|how many|(?<![a-z])(?:most|strongest|largest|biggest|top|why|report|watch|alert|notify|warn|file|table|safe|dangerous)(?![a-z])/;
const DROP = /^(?:землетрясени\S*|толчк\S*|пожар\S*|горел\S*|горит|шел|шли|ураган\S*|тайфун\S*|циклон\S*|двига\S*|путь|пути|проше\S*|прошл\S*|распростран\S*|происходи\S*|появля\S*|истори\S*|хроник\S*|порядку|времени|покажи\S*|тепловы\S*|аномали\S*|две|два|три|день|дней|дня|всё|все|время|планете|сілкін\S*|сілкініс\S*|өрт\S*|дауыл\S*|көрсет\S*|тарих\S*|ретімен|соңғы|өткен|айдағы|айда|аптадағы|апталық|қалай|қозғал\S*|жүр\S*|жолы?|бір|күнгі|күндегі|күн\S*|сайын|show|earthquakes?|quakes?|fires?|wildfires?|hurricanes?|typhoons?|cyclones?|storms?|timeline|history|over|during|past|last|months?|weeks?|days?|did|move[ds]?|moving|spread|happen\S*|path|track|order|time)$/;

/** Yes or no is what is happening now. */
const WHETHER = /(?<![а-яё])ли(?![а-яё])|(?<![а-яәғқңөұүһі])(?:ма|ме|ба|бе|па|пе)[?\s]*$|^(?:is|are|was|were|has|have|did|will) /;

export type Kind = 'earthquake' | 'fire';
const daysOf = (low: string): number => {
  const n = /(\d+)[ -]?(?:дн|күн|day)/.exec(low);
  if (n) return Math.min(365, Math.max(1, Number(n[1])));
  if (/две недел|екі апта|two weeks/.test(low)) return 14;
  if (/недел|апта|week/.test(low)) return 7;
  if (/сутки|за день|сегодня|тәулік|бүгін|today|last day|past day/.test(low)) return 1;
  return 30;
};

/** What happened, in the order it did. */
export const readHistory: Reader = (text) => {
  const low = text.toLowerCase();
  const topic = topicOf(low);
  if ((topic !== 'quakes' && topic !== 'fires' && topic !== 'storms') || OTHERS.test(low) || WHETHER.test(low)) return null;
  if (topic === 'storms') return PATH.test(low) || COURSE.test(low) || PERIOD.test(low) ? async (d) => (await import('./history')).stormHistory(d) : null;
  if (!PERIOD.test(low) && !COURSE.test(low)) return null;
  const where = nameIn(text, DROP);
  return async (d) => (await import('./history')).history(topic === 'quakes' ? 'earthquake' : 'fire', daysOf(low), where, d);
};
