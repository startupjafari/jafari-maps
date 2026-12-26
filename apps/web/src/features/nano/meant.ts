import { spot } from './names';
import { topicOf } from './topics';

/*
 * What is meant of what was said: "not the planes, show the fires" asks for fires alone, and "show Osaka and make a report on it" asks for two
 * things one after the other. Nothing is added; words that say no are taken out before the request is read.
 */

/** Begins a part that says what is not wanted. */
const NO = /^(?:(?:ну|а|и|но|да|только|просто|уже|пожалуйста|and|but|please|just|ок|ok)\s+)*(?:не(?:т|\s+(?:надо|нужн[оаы]|хочу|показывай(?:те)?|включай|рисуй|открывай|лети))?|без|кроме|убери(?:те)?|спрячь|скрой|выключи(?:те)?|отключи|забудь(?:\s+про)?|хватит|no(?:t)?(?:\s+(?:the|more))?|do(?:n['’]?t|\s+not)\s+(?:show|want|need|fly|go|open)|hide|forget(?:\s+about)?|skip|without|remove|turn\s+off|switch\s+off|never\s+mind)(?=\s|$)/i;
/** These begin so and are questions: "не опасно ли", "нет ли там пожаров", "не подскажешь", "isn't it". */
const ASKS = /^(?:(?:а|ну|и)\s+)?(?:не|нет)\s+(?:опасно|подскаж|скаж|знаешь|мог|могли|горит|тряс|холодно|жарко|\S+\s+ли(?=\s|$)|ли(?=\s|$))/i;
/** In Kazakh the word for "no" comes after the name. */
const KK_NO = /(?:^|[\s,])(?:емес|керек\s+емес|керегі\s+жоқ|қажет\s+емес|көрсетпе|қоспа|өшір(?:іп)?|алып\s+таста)[\s,]*(?:,|\s)\s*(?=\S)/i;
/** Something is left to ask for: a place, a topic, or a word with a capital letter. */
const says = (s: string) => spot(s).length > 0 || topicOf(s) !== null || /\s[A-ZА-ЯЁӘҒҚҢӨҰҮҺІ]\p{L}/u.test(` ${s.replace(/^\s*\p{Lu}/u, (c) => c.toLowerCase())}`);

/** The request without what it says it does not want. */
export function wanted(text: string): string {
  let s = text.trim();
  const kk = KK_NO.exec(s);
  if (kk) {
    const after = s.slice(kk.index + kk[0].length);
    if (says(after)) s = after;
  }
  // "Не Москву, а Казань", "not London but Dublin": the part ends where the wish begins.
  s = s.replace(/(^|[\s,])((?:только |just )?не\s+\S+(?:\s+\S+){0,2}?)\s*,?\s+(?:а|но|лучше)\s+(?=\S)/gi, (m, before: string, no: string, at: number) => (ASKS.test(no) || !says(s.slice(at + m.length)) ? m : `${before}, `));
  s = s.replace(/(^|[\s,])(?:not|no)\s+(?:the\s+)?\S+(?:\s\S+)?\s*,?\s+but\s+(?=\S)/gi, '$1');
  // "Рим вместо Парижа", "Dublin instead of London".
  s = s.replace(/\s*,?\s+(?:вместо|а не|но не|instead of|rather than|but not|and not|без|кроме|without|except)\s+(?:the\s+)?[^,.;!?]+?(?=\s+(?:и|а|но|and|but|потом|then)\s|[,.;!?]|$)/gi, (m, at: number) => (says(s.slice(0, at)) ? '' : m));
  const parts = s.split(/(?<=[,;.!])\s*|\s+[-–—]\s+/).filter((x) => x.trim());
  if (parts.length > 1) {
    const kept = parts.filter((p) => !NO.test(p.trim()) || ASKS.test(p.trim()));
    if (kept.length && kept.length < parts.length && says(kept.join(' '))) s = kept.join(' ');
  }
  // "Hide the planes and show me the quakes."
  const both = /^(.+?)\s+(?:и|а|and|then|но|but)\s+(.+)$/i.exec(s);
  if (both && NO.test(both[1]!) && !ASKS.test(both[1]!) && says(both[2]!)) s = both[2]!;
  return s.replace(/^[\s,;.!]+|[\s,;]+$/g, '').trim() || text;
}

/** Words that a second request begins with, or a Kazakh one ends with. */
const ORDER = /(?:^|\s)(?:покажи(?:те)?|сделай(?:те)?|составь(?:те)?|подготовь(?:те)?|построй(?:те)?|проложи(?:те)?|сравни(?:те)?|расскажи(?:те)?|скажи|лети|слетай|открой|найди|узнай|show|make|build|prepare|create|compare|tell|fly|take|give|find|draw|get|жаса|жасап|көрсет|салыстыр|айт|ұш|дайында|сал|аш|тап)(?:ш[ыі]|ып|іп)?(?=[\s,.!?]|$)/i;
const BETWEEN = /\s*[,;.]?\s+(?:(?:а|и|and|ал)\s+)?(?:потом|затем|после этого|ещ[её]|также|заодно|плюс|then|also|plus|afterwards|after that|содан кейін|содан соң|сосын|кейін|сондай-ақ|және|и|and|мен|пен|бен)\s+(?:(?:потом|затем|ещ[её]|также|then|also|please|пожалуйста)\s+)?/gi;
/** A report, a way or a comparison said by its name. */
const DOING = /отч[её]т|справк|pdf|пдф|маршрут|дорог|есеп|сравн|салыстыр|report|route|compar/i;

/** The first request and the one after it; `null`: there is only one. */
export function twoOf(text: string): { first: string; next: string } | null {
  for (const m of text.matchAll(BETWEEN)) {
    const [a, b] = [text.slice(0, m.index).trim(), text.slice(m.index + m[0].length).trim()];
    if (!a || b.split(/\s+/).length < 2 && !topicOf(b)) continue;
    const [ta, tb] = [topicOf(a), topicOf(b)];
    const does = DOING.test(b) || ORDER.test(b);
    // "Прагу, а потом Вену" is one show of two places; "погода в Осло и Бергене" is one topic for both.
    if (!(does ? (says(b) || DOING.test(b)) && (ta || DOING.test(a) || ORDER.test(a)) : tb && ta && tb !== ta)) continue;
    // "Show Rome and then show Athens" is a tour.
    if (does && !tb && !ta && !DOING.test(b) && !DOING.test(a)) continue;
    // "Покажи и сравни Рим и Афины": the first part has nothing to show yet.
    if (!spot(a).length && !ta && !/\s[A-ZА-ЯЁӘҒҚҢӨҰҮҺІ]/.test(a)) continue;
    // "Сравни погоду и воздух в Осло": the place stands in the second part alone.
    if (!spot(a).length && spot(b).length && !does) continue;
    const name = !spot(b).length && spot(a)[0]?.name;
    return { first: a, next: name && !/(?:^|\s)(?:н[её]м|ней|него|неё|нее|туда|там|сол|ол|оны|it|there|этом|этому|нему|них|them)(?=[\s,.!?]|$)/i.test(b) ? `${b} — ${name}` : b };
  }
  return null;
}
