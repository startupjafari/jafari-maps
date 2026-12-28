import { readFleetText } from './fleet-words';
import type { Hazard } from './mine-events';
import { type Ask, BACK_WORDS, DAY_WORDS, HAZARD_WORDS, type Have, KM, MINE, NEAR, readAsk, SMALL, THREAT, ZONE } from './mine-read';
import { STOP } from './own-ask';

/* Requests to keep an eye on something. Words only. */

export type WatchAsk =
  | { do: 'list' }
  /** `name`: as it was said, may be empty. */
  | { do: 'stop'; name: string }
  | { do: 'start'; hazards: Hazard[]; km: number | null; magnitude: number | null; own: Ask | null; place: string };

const FOLLOW = /(?<!\p{L})(?:последи|проследи|следи|следить|присматривай|присмотри|наблюдай|понаблюдай|отслеживай|мониторь|бақыла|бақылап\s+(?:тұр|отыр)|қадағала|watch|keep\s+(?:an\s+)?eye\s+on|keep\s+watch(?:ing)?|monitor)(?!\p{L})/iu;
const TELL = /(?<!\p{L})(?:сообщ(?:и|ай|ите)|предупре(?:ди|ждай|дите)|уведом(?:и|ляй|ите)|оповести|оповещай|дай\s+знать|скажи|хабарла|хабар\s+бер|ескерт|айт(?:ып\s+(?:қой|тұр))?|tell\s+me|let\s+me\s+know|warn(?:\s+me)?|notify(?:\s+me)?|alert(?:\s+me)?)(?!\p{L})/iu;
const WHEN = /(?<!\p{L})(?:если|когда|как\s+только|болса|шықса|пайда\s+болса|when|if|about|о|об|туралы|of)(?!\p{L})/iu;
/** They join a request to its event and are no condition of a table. */
const CLAUSE = /(?<!\p{L})(?:если|когда|как\s+только|вдруг|появ\p{L}*|возникн\p{L}*|начн\p{L}*|болса|шықса|пайда|туралы|when(?:ever)?|if|about|appears?|starts?|happens?)(?!\p{L})/giu;
/** "Tell me when there was the last earthquake" is a question. */
const PAST = /(?<!\p{L})(?:когда\s+(?:был|случил|произош)|when\s+(?:was|were|did)|қашан)/iu;
const STOPS = /(?<!\p{L})(?:перестань|прекрати|хватит|больше\s+не|не\s+надо|не\s+нужно|не\s+следи|отмени|убери|удали|stop|cancel|remove|don['’]t|no\s+longer|тоқтат\p{L}*|бақылама|қой)(?!\p{L})/iu;
const WATCH_WORD = /(?<!\p{L})(?:след(?:ить|и)|слежк\p{L}*|слежени\p{L}*|наблюд\p{L}*|отслежива\p{L}*|предупрежда\p{L}*|уведомля\p{L}*|бақыла\p{L}*|watch(?:ing|es)?|monitor(?:ing)?)(?!\p{L})/iu;
const LIST = /(?:за\s+чем\s+(?:ты\s+|вы\s+|сейчас\s+)*(?:следи|наблюда)|что\s+(?:ты\s+|вы\s+|сейчас\s+)*(?:отслежива|наблюда)|(?:мои|список|покажи|какие)(?:\s+\p{L}+)?\s+наблюдени|нені\s+(?:сен\s+|қазір\s+)*(?:бақыла|қадағала)|бақылау(?:лар)?(?:ым)?\s*(?:тізім|көрсет)|what\s+(?:are\s+you|do\s+you)\s+(?:watch|monitor)|(?:my|list(?:\s+of)?|show|all)\s+(?:the\s+|my\s+)?watch(?:es|list))/iu;
/** Others watch these; a watch of this kind knows only events of the Earth. */
const OTHERS = /(?<!\p{L})(?:спутник|мкс|самол[её]т|рейс|борт|ракет|корабл|суд(?:но|на|ном)|поезд|автобус|камер|погод|солнц|лун|iss(?!\p{L})|satellite|plane|aircraft|flight|rocket|ship|vessel|train|bus|camera|weather|sun(?!\p{L})|moon|жерсерік|ұшақ|зымыран|кеме|пойыз|ауа\s+райы)/iu;
const FILLER = /(?<!\p{L})(?:within|за|мне|меня|нас|пожалуйста|что-то|что-нибудь|чем-нибудь|опасн\p{L}*|событи\p{L}*|появ\p{L}*|будет|начн\p{L}*|возникн\p{L}*|нов\p{L}*|город\p{L}*|район\p{L}*|оқиға\p{L}*|қаупі|маған|қала\p{L}*|please|there|happens?|happening|anything|something|starts?|appears?|new|events?|city|for|on|over|the|me|any|болса|шықса|пайда|если|когда|как|только|when|if|about|туралы)(?!\p{L})/giu;

const words = (s: string) => s.split(/[\s,;:!?«»"“”]+/).filter((w) => w && !STOP.has(w.toLowerCase()) && !SMALL.test(w.toLowerCase()));
/** `null`: nothing is to be watched. */
export function readWatching(text: string, have: Have): WatchAsk | null {
  const plain = text.replace(/ё/g, 'е').replace(/[?!«»"“”.]+(?=\s|$)|[«»"“”]/g, ' ').trim();
  if (OTHERS.test(plain) || readFleetText(text, false)?.kind === 'off') return null;
  if (LIST.test(plain)) return { do: 'list' };
  if (STOPS.test(plain) && WATCH_WORD.test(plain)) {
    const name = words(plain.replace(new RegExp(STOPS, 'giu'), ' ').replace(new RegExp(WATCH_WORD, 'giu'), ' ').replace(FILLER, ' ')).join(' ');
    return { do: 'stop', name };
  }
  const hazards = HAZARD_WORDS.filter(([, r]) => ((r.lastIndex = 0), r.test(plain))).map(([h]) => h);
  const follow = FOLLOW.test(plain);
  if (!follow && !(TELL.test(plain) && WHEN.test(plain) && hazards.length && !PAST.test(plain))) return null;
  const bare = plain.replace(new RegExp(follow ? FOLLOW : TELL, 'giu'), ' ');
  // Whose places are meant is read as in a question about them.
  const asked = bare.replace(CLAUSE, ' ');
  const own = readAsk(asked, have) ?? (hazards.length ? null : readAsk(`${asked} под угрозой`, have));
  const far = KM.exec(plain);
  const m = /(?:магнитуд\p{L}*|magnitude|(?<!\p{L})[mм])\s*(?:от|выше|больше|сильнее|above|over|of|from)?\s*(\d(?:[.,]\d)?)|(?:сильнее|stronger\s+than|(?:above|over)(?=\s+\d(?:[.,]\d)?(?!\s*(?:km|kilomet|mile|\d))))\s+(\d(?:[.,]\d)?)/iu.exec(plain);
  const said = { hazards, km: far ? Number(far[1]!.replace(',', '.')) : null, magnitude: hazards.includes('quakes') && m ? Number((m[1] ?? m[2])!.replace(',', '.')) : null };
  if (own && own.is !== 'closest' && !own.sky) return { do: 'start', ...said, own, place: '' };
  let rest = bare.replace(KM, ' ').replace(m?.[0] ?? '\0', ' ');
  for (const r of [...HAZARD_WORDS.map(([, r]) => r), NEAR, ZONE, THREAT, MINE, ...DAY_WORDS, ...BACK_WORDS]) rest = rest.replace(new RegExp(r.source, 'giu'), ' ');
  const place = words(rest.replace(FILLER, ' ')).join(' ');
  if (place.length > 60) return null;
  // Only a kind of event was named: near whatever the user has.
  const mine: Ask | null = !place && (have.table || have.places) ? { is: 'near', hazards, sky: null, day: 0, km: said.km, zone: false, days: null, magnitude: said.magnitude, place: '', n: 1, of: 'any', rest: '' } : null;
  return { do: 'start', ...said, own: mine, place };
}
