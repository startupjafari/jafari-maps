import type { Language } from '@jafari/maps';

type Gender = 'm' | 'f' | 'n';
const RU = {
  ones: ['', 'один', 'два', 'три', 'четыре', 'пять', 'шесть', 'семь', 'восемь', 'девять', 'десять', 'одиннадцать', 'двенадцать', 'тринадцать', 'четырнадцать', 'пятнадцать', 'шестнадцать', 'семнадцать', 'восемнадцать', 'девятнадцать'],
  tens: ['', '', 'двадцать', 'тридцать', 'сорок', 'пятьдесят', 'шестьдесят', 'семьдесят', 'восемьдесят', 'девяносто'],
  hundreds: ['', 'сто', 'двести', 'триста', 'четыреста', 'пятьсот', 'шестьсот', 'семьсот', 'восемьсот', 'девятьсот'],
};
const EN = {
  ones: ['', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten', 'eleven', 'twelve', 'thirteen', 'fourteen', 'fifteen', 'sixteen', 'seventeen', 'eighteen', 'nineteen'],
  tens: ['', '', 'twenty', 'thirty', 'forty', 'fifty', 'sixty', 'seventy', 'eighty', 'ninety'],
};
const KK = {
  ones: ['', 'бір', 'екі', 'үш', 'төрт', 'бес', 'алты', 'жеті', 'сегіз', 'тоғыз'],
  tens: ['', 'он', 'жиырма', 'отыз', 'қырық', 'елу', 'алпыс', 'жетпіс', 'сексен', 'тоқсан'],
};
/** One, two to four, five and more; a fraction takes the second: "пять целых три десятых метра". */
type Three = readonly [string, string, string];
const pick = (n: number, [one, few, many]: Three) => {
  const [a, b] = [n % 10, n % 100];
  return a === 1 && b !== 11 ? one : a > 1 && a < 5 && (b < 12 || b > 14) ? few : many;
};

/** Below a thousand. */
function small(l: Language, n: number, g: Gender): string[] {
  const [h, rest] = [Math.floor(n / 100), n % 100];
  if (l === 'kk') return [h > 1 ? KK.ones[h]! : '', h ? 'жүз' : '', KK.tens[Math.floor(rest / 10)]!, KK.ones[rest % 10]!];
  if (l === 'en') {
    const two = rest < 20 ? EN.ones[rest]! : [EN.tens[Math.floor(rest / 10)]!, EN.ones[rest % 10]!].filter(Boolean).join('-');
    return [h ? `${EN.ones[h]} hundred` : '', h && two ? 'and' : '', two];
  }
  const last = rest < 20 ? rest : rest % 10;
  const one = last === 1 ? { m: 'один', f: 'одна', n: 'одно' }[g] : last === 2 && g === 'f' ? 'две' : RU.ones[last]!;
  return [RU.hundreds[h]!, rest < 20 ? '' : RU.tens[Math.floor(rest / 10)]!, one];
}
const SCALES: readonly [number, Record<Language, Three>, Gender][] = [
  [1e12, { ru: ['триллион', 'триллиона', 'триллионов'], kk: ['триллион', 'триллион', 'триллион'], en: ['trillion', 'trillion', 'trillion'] }, 'm'],
  [1e9, { ru: ['миллиард', 'миллиарда', 'миллиардов'], kk: ['миллиард', 'миллиард', 'миллиард'], en: ['billion', 'billion', 'billion'] }, 'm'],
  [1e6, { ru: ['миллион', 'миллиона', 'миллионов'], kk: ['миллион', 'миллион', 'миллион'], en: ['million', 'million', 'million'] }, 'm'],
  [1e3, { ru: ['тысяча', 'тысячи', 'тысяч'], kk: ['мың', 'мың', 'мың'], en: ['thousand', 'thousand', 'thousand'] }, 'f'],
];
/** A whole number that is not negative, below 10¹⁵. */
export function whole(l: Language, n: number, g: Gender = 'm'): string {
  if (n === 0) return { ru: 'ноль', kk: 'нөл', en: 'zero' }[l];
  const out: string[] = [];
  let rest = n;
  for (const [size, names, gender] of SCALES) {
    const k = Math.floor(rest / size);
    if (k) out.push(...small(l, k, gender), l === 'ru' ? pick(k, names.ru) : names[l][0]);
    rest %= size;
  }
  return [...out, ...small(l, rest, g)].filter(Boolean).join(' ');
}

const PARTS: Record<'ru' | 'kk', readonly (readonly [string, string])[]> = {
  ru: [['десятая', 'десятых'], ['сотая', 'сотых'], ['тысячная', 'тысячных']],
  kk: [['оннан', ''], ['жүзден', ''], ['мыңнан', '']],
};
/** `part`: the digits after the comma. */
function number(l: Language, int: number, part: string, g: Gender): string {
  const cut = part.replace(/0+$/, '').slice(0, 3);
  if (!cut) return whole(l, int, g);
  if (l === 'en') return `${whole(l, int)} point ${[...cut].map((c) => (c === '0' ? 'oh' : EN.ones[Number(c)])).join(' ')}`;
  const [one, many] = PARTS[l][cut.length - 1]!;
  const n = Number(cut);
  if (l === 'kk') return `${whole(l, int)} бүтін ${one} ${whole(l, n)}`;
  return `${whole(l, int, 'f')} ${int % 10 === 1 && int % 100 !== 11 ? 'целая' : 'целых'} ${whole(l, n, 'f')} ${n % 10 === 1 && n % 100 !== 11 ? one : many}`;
}

/** What stands after a number, as it is written on the screen, and how it is said. */
type Unit = [RegExp, Three, Gender?];
const UNITS: Record<Language, readonly Unit[]> = {
  ru: [
    [/^°C/, ['градус', 'градуса', 'градусов']],
    [/^°/, ['градус', 'градуса', 'градусов']],
    [/^%/, ['процент', 'процента', 'процентов']],
    [/^м³\/с/, ['кубический метр в секунду', 'кубических метра в секунду', 'кубических метров в секунду']],
    [/^мкг\/м³/, ['микрограмм на кубический метр', 'микрограмма на кубический метр', 'микрограммов на кубический метр']],
    [/^м\/с/, ['метр в секунду', 'метра в секунду', 'метров в секунду']],
    [/^км\/ч/, ['километр в час', 'километра в час', 'километров в час']],
    [/^чел\.\/км²/, ['человек на квадратный километр', 'человека на квадратный километр', 'человек на квадратный километр']],
    [/^чел\./, ['человек', 'человека', 'человек']],
    [/^лет(?!\p{L})/u, ['год', 'года', 'лет']],
    [/^км²/, ['квадратный километр', 'квадратных километра', 'квадратных километров']],
    [/^м²/, ['квадратный метр', 'квадратных метра', 'квадратных метров']],
    [/^км(?!\p{L})/u, ['километр', 'километра', 'километров']],
    [/^мм(?!\p{L})/u, ['миллиметр', 'миллиметра', 'миллиметров']],
    [/^см(?!\p{L})/u, ['сантиметр', 'сантиметра', 'сантиметров']],
    [/^мин(?!\p{L})/u, ['минута', 'минуты', 'минут'], 'f'],
    [/^м(?!\p{L})/u, ['метр', 'метра', 'метров']],
    [/^ч(?!\p{L})/u, ['час', 'часа', 'часов']],
    [/^гПа/, ['гектопаскаль', 'гектопаскаля', 'гектопаскалей']],
    [/^МВт/, ['мегаватт', 'мегаватта', 'мегаватт']],
    [/^га(?!\p{L})/u, ['гектар', 'гектара', 'гектаров']],
    [/^млрд\s\$/, ['миллиард долларов', 'миллиарда долларов', 'миллиардов долларов']],
    [/^(?:межд\.\s)?\$/, ['доллар', 'доллара', 'долларов']],
    [/^тг(?!\p{L})/u, ['тенге', 'тенге', 'тенге'], 'n'],
  ],
  kk: (
    [
      [/^°C/, 'градус'], [/^°/, 'градус'], [/^%/, 'пайыз'], [/^м³\/с/, 'текше метр секундына'], [/^мкг\/м³/, 'микрограмм текше метрге'], [/^м\/с/, 'метр секундына'], [/^км\/сағ/, 'километр сағатына'],
      [/^адам\/км²/, 'адам шаршы километрге'], [/^км²/, 'шаршы километр'], [/^м²/, 'шаршы метр'], [/^км(?!\p{L})/u, 'километр'], [/^мм(?!\p{L})/u, 'миллиметр'], [/^см(?!\p{L})/u, 'сантиметр'], [/^мин(?!\p{L})/u, 'минут'],
      [/^м(?!\p{L})/u, 'метр'], [/^гПа/, 'гектопаскаль'], [/^МВт/, 'мегаватт'], [/^га(?!\p{L})/u, 'гектар'], [/^млрд\s\$/, 'миллиард доллар'], [/^(?:халықар\.\s)?\$/, 'доллар'], [/^тг(?!\p{L})/u, 'теңге'],
    ] as [RegExp, string][]
  ).map(([r, w]): Unit => [r, [w, w, w]]),
  en: (
    [
      [/^°C?/, 'degree', 'degrees'], [/^%/, 'percent', 'percent'], [/^m³\/s/, 'cubic metre per second', 'cubic metres per second'], [/^µg\/m³/, 'microgram per cubic metre', 'micrograms per cubic metre'],
      [/^m\/s/, 'metre per second', 'metres per second'], [/^km\/h/, 'kilometre per hour', 'kilometres per hour'], [/^people\/km²/, 'person per square kilometre', 'people per square kilometre'],
      [/^km²/, 'square kilometre', 'square kilometres'], [/^m²/, 'square metre', 'square metres'], [/^km(?!\p{L})/u, 'kilometre', 'kilometres'], [/^mm(?!\p{L})/u, 'millimetre', 'millimetres'], [/^cm(?!\p{L})/u, 'centimetre', 'centimetres'],
      [/^mi(?!\p{L})/u, 'mile', 'miles'], [/^min(?!\p{L})/u, 'minute', 'minutes'], [/^m(?!\p{L})/u, 'metre', 'metres'], [/^h(?!\p{L})/u, 'hour', 'hours'], [/^hPa/, 'hectopascal', 'hectopascals'], [/^MW/, 'megawatt', 'megawatts'],
      [/^ha(?!\p{L})/u, 'hectare', 'hectares'], [/^\$\sbn/, 'billion dollars', 'billion dollars'], [/^(?:intl\s)?\$/, 'dollar', 'dollars'], [/^KZT/, 'tenge', 'tenge'],
    ] as [RegExp, string, string][]
  ).map(([r, one, many]): Unit => [r, [one, many, many]]),
};
const WORDS: Record<Language, { magnitude: string; atLeast: string; about: string; minus: string; by: string; to: string }> = {
  ru: { magnitude: 'магнитуда', atLeast: 'не меньше', about: 'примерно', minus: 'минус', by: 'на', to: '—' },
  kk: { magnitude: 'магнитуда', atLeast: 'кемінде', about: 'шамамен', minus: 'минус', by: 'көбейту', to: '—' },
  en: { magnitude: 'magnitude', atLeast: 'at least', about: 'about', minus: 'minus', by: 'by', to: 'to' },
};
/** An ear keeps three figures; more of them only take time. */
const LONG = 10_000;

const NUMBER = /(^|[^\p{L}\p{N}])([−-]?)(\d{1,3}(?:[\s,]\d{3})+(?!\d)|\d+)(?:([.,])(\d+))?/gu;
/** A text with numbers and units as they are said, for a voice that knows only words. */
export function aloud(text: string, l: Language): string {
  const w = WORDS[l];
  const plain = text
    .replace(/[\u00A0\u202F\u2009]/g, ' ')
    .replace(/(\d)\s*[×x]\s*(?=\d)/g, `$1 ${w.by} `)
    .replace(/(^|[^\p{L}])[MМ]\s(?=\d)/gu, `$1${w.magnitude} `)
    .replace(/≥\s?/g, `${w.atLeast} `)
    .replace(/≈\s?|~(?=\d)/g, `${w.about} `)
    .replace(/(\d):(?=\d)/g, '$1 ')
    .replace(/\s→\s/g, ` ${w.to} `)
    .replace(/\s·\s/g, ', ')
    .replace(/(\d)[–—](?=\d)/g, '$1 — ')
    // A dollar stands before the number in English.
    .replace(/\$(\d[\d,. ]*\d|\d)/g, '$1 $');
  let out = '';
  let at = 0;
  for (const m of plain.matchAll(NUMBER)) {
    if (m.index < at) continue;
    const [all, before, sign, int, mark, part] = m;
    // A comma parts thousands in English only, and a dot is never a decimal mark elsewhere… except in what comes from sources.
    const grouped = l === 'en' ? int! : int!.replace(/,.*/, '');
    const cut = int!.length - grouped.length;
    const digits = cut ? int!.slice(grouped.length + 1) : (part ?? '');
    let n = Number(grouped.replace(/[\s,]/g, ''));
    let end = m.index + all.length;
    if (cut && mark) end -= mark.length + part!.length;
    // Numbers of phones and the like are said as they are.
    if (!Number.isSafeInteger(n) || n >= 1e15) continue;
    let tail = plain.slice(end);
    const gap = /^\s/.test(tail) ? 1 : 0;
    const unit = UNITS[l].find(([r]) => r.test(tail.slice(gap)));
    const fraction = digits.replace(/0+$/, '');
    let about = '';
    if (n >= LONG) {
      const step = 10 ** (String(n).length - 3);
      const round = Math.round(n / step) * step;
      if (round !== n && !plain.slice(0, m.index).endsWith(w.about)) about = `${w.about} `;
      n = round;
    }
    out += plain.slice(at, m.index) + before + (sign ? `${w.minus} ` : '') + about + number(l, n, n >= LONG ? '' : fraction, unit?.[2] ?? 'm');
    if (unit) {
      const said = unit[0].exec(tail.slice(gap))![0];
      const name = fraction && n < LONG ? unit[1][1] : l === 'ru' ? pick(n, unit[1]) : unit[1][n === 1 ? 0 : 1];
      out += ` ${name}`;
      end += gap + said.length;
      tail = plain.slice(end);
    }
    // Words must not grow together.
    if (/^\p{L}/u.test(tail)) out += ' ';
    at = end;
  }
  return (out + plain.slice(at)).replace(/[()«»“”"]/g, ' ').replace(/\s+([,.!?:])/g, '$1').replace(/\s+/g, ' ').trim();
}

/** One sentence after another, each with its end. */
export const sentences = (...parts: (string | null | undefined)[]) =>
  parts
    .map((p) => p?.trim())
    .filter((p): p is string => !!p)
    .map((p) => (/[.!?…]$/.test(p) ? p : `${p}.`))
    .join(' ');
