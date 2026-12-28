import { spot } from './names';
import { topicOf } from './topics';

/*
 * Several orders in one request: "show Osaka, then make a report on it and switch the light theme on". Each part has to be an order of its
 * own, otherwise it is a list of places or of errands, and those are read as a whole by others.
 */

/** As many as are carried out one after the other. */
export const MOST_ORDERS = 4;

const VERB_RU = 'покажи|покажите|лети|слетай|полетели|перейди|сделай|сделайте|составь|подготовь|построй|проложи|сравни|расскажи|найди|открой|включи|включите|выключи|отключи|убери|скрой|запомни|посчитай|скажи|узнай|сохрани|отметь|переключи|переключись|скачай|выполни|приблизь|отдали|поверни';
const VERB_EN = 'show|fly|go|make|build|prepare|create|compare|tell|find|open|turn|switch|enable|disable|hide|remember|count|say|save|zoom|run|download|undo';
const STARTS = new RegExp(`^(?:${VERB_RU}|${VERB_EN})(?=\\s|$)`, 'i');
/** In Kazakh the verb closes the part; before another one it ends in -п. */
const ENDS_KK = /\s(?:көрсет|ұш|қос|өшір|сөндір|жаса|айт|тап|сал|салыстыр|аш|сақта|дайында|есепте)(?:іп|ып|п)?(?:ші|шы|іңіз|ыңыз)?$/i;
/** The look and the language need no verb: "light theme". */
const LOOK = /^(?:т[её]мная|светлая|ночная|дневная|dark|light|қараңғы|күңгірт|ашық|жарық)\s+(?:тема|режим|theme|mode|тақырып)$/i;
const THEN = '(?:(?:а|и|and|ал|және)\\s+)?(?:потом|затем|после этого|then|after that|afterwards|содан кейін|содан соң|сосын)\\s+';
const CUT = new RegExp(`\\s*;\\s*|\\s*[,.]?\\s+${THEN}|\\s*,\\s*(?=(?:(?:а|и|and)\\s+)?(?:${VERB_RU}|${VERB_EN}|т[её]мная|светлая|ночная|dark|light|қараңғы|ашық|күңгірт)\\s)|\\s+(?:и|а|and)\\s+(?=(?:${VERB_RU}|${VERB_EN}|т[её]мная тема|светлая тема|dark theme|light theme)(?:\\s|$))|(?<=(?:көрсет|ұш|қос|өшір|сөндір|жаса|тап|сал|салыстыр|аш|сақта|дайында|есепте)(?:іп|ып|п)),?\\s+(?:және\\s+)?(?=\\S+\\s+\\S)|\\s*,\\s*(?:және\\s+)?(?=[^,]+\\s(?:көрсет|қос|өшір|сөндір|жаса|айт|сал|салыстыр)\\S*$)`, 'i');
/** Not a show: it is done at once and does not wait to be looked at. */
export const QUICK = /^(?:включи|включите|выключи|отключи|убери|скрой|переключи|переключись|запомни|сохрани|turn|switch|enable|disable|hide|remember|save)(?=\s)|\s(?:қос|өшір|сөндір|сақта)(?:іп|ып|п)?(?:ші|шы)?$/i;
/** "Make a report", "compare them": it is about what the parts before it have shown. */
const ABOUT_IT = /отч[её]т|справк|pdf|пдф|есеп|report/i;
const PRONOUN = /(?:^|\s)(?:н[её]м|ней|него|неё|нее|туда|там|сол|ол|оны|it|there|этом|этому|нему|них|them)(?=[\s,.!?]|$)/i;

/** Two to four orders, or `null`: it is one request. Two shows in a row are left to meant.ts, which knows more about them. */
export function ordersOf(text: string): string[] | null {
  if (!CUT.test(text)) return null;
  const parts = text.split(new RegExp(CUT.source, 'gi')).map((s) => s?.replace(/^(?:и|а|and|және)\s+/i, '').replace(/[\s,.]+$/, '').trim()).filter(Boolean);
  if (parts.length < 2 || !parts.every((p) => STARTS.test(p) || ENDS_KK.test(` ${p}`) || LOOK.test(p))) return null;
  const quick = parts.some((p) => QUICK.test(p) || LOOK.test(p));
  if (parts.length === 2 && !quick) return null;
  // "Hide the planes and show the quakes" is one wish said in two ways (meant.ts).
  if (parts.length === 2 && /^(?:выключи|отключи|убери|скрой|hide|disable|(?:turn|switch) off)(?=\s)/i.test(parts[0]!) && !QUICK.test(parts[1]!) && !LOOK.test(parts[1]!)) return null;
  // "Включи аэропорты, выключи облака" is one order to the switches.
  if (parts.every((p) => (QUICK.test(p) || LOOK.test(p)) && !spot(p).length && !/^(?:запомни|сохрани|remember|save)|сақта/i.test(p))) return null;
  // "Find a bank, find a chemist and build a way": the last one is made of the others.
  if (parts.some((p) => /^(?:построй|проложи|build|make|сделай)\s+(?:a\s+|the\s+)?(?:маршрут|route|way)$/i.test(p))) return null;
  let place = '';
  return parts.slice(0, MOST_ORDERS).map((p) => {
    const own = spot(p)[0];
    if (own) place = own.name;
    // "Көрсетіп" before another order is "көрсет" alone.
    const whole = p.replace(/(көрсет|ұш|қос|өшір|сөндір|жаса|айт|тап|сал|салыстыр|аш|сақта|дайында|есепте)(?:іп|ып|п)$/i, '$1');
    return !own && place && ABOUT_IT.test(p) && !PRONOUN.test(p) && !topicOf(p) ? `${whole} — ${place}` : whole;
  });
}
