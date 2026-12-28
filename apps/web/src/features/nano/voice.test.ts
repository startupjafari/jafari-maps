import { expect, test } from 'vitest';
import { Ear, wavOf } from './voice-listen';
import { aloud, sentences, whole } from './voice-words';

test('numbers are said in words', () => {
  expect(whole('ru', 0)).toBe('ноль');
  expect(whole('ru', 1_002_021)).toBe('один миллион две тысячи двадцать один');
  expect(whole('ru', 211_000, 'f')).toBe('двести одиннадцать тысяч');
  expect(whole('kk', 1_100)).toBe('бір мың жүз');
  expect(whole('kk', 345)).toBe('үш жүз қырық бес');
  expect(whole('en', 8_849)).toBe('eight thousand eight hundred and forty-nine');
});

test.each([
  ['ru', 'Высота над морем: 8\u00A0849\u00A0м', 'Высота над морем: восемь тысяч восемьсот сорок девять метров'],
  ['ru', 'Температура: -21\u00A0°C', 'Температура: минус двадцать один градус'],
  ['ru', 'Ветер 2,5\u00A0м/с', 'Ветер две целых пять десятых метра в секунду'],
  ['ru', 'Живёт в квадрате 20 × 20 км: 1\u00A0234\u00A0567', 'Живёт в квадрате двадцать на двадцать километров: примерно один миллион двести тридцать тысяч'],
  ['ru', 'M\u00A06,1 · Хонсю', 'магнитуда шесть целых одна десятая, Хонсю'],
  ['ru', '12 ч 1 мин', 'двенадцать часов одна минута'],
  ['ru', 'Алматы → Астана', 'Алматы — Астана'],
  ['ru', 'Рейс А320 и G7', 'Рейс А320 и G7'],
  ['kk', 'Биіктігі: 7\u00A0010\u00A0м', 'Биіктігі: жеті мың он метр'],
  ['kk', '5,3\u00A0км', 'бес бүтін оннан үш километр'],
  ['en', 'Population: 1,250,000', 'Population: one million two hundred and fifty thousand'],
  ['en', 'Wind: 1.5\u00A0m/s', 'Wind: one point five metres per second'],
  ['en', 'GDP per person, 2024: $12,345', 'GDP per person, two thousand twenty-four: about twelve thousand three hundred dollars'],
  ['en', '1\u00A0km', 'one kilometre'],
] as const)('%s: %s', (lang, text, said) => expect(aloud(text, lang)).toBe(said));

test('sentences have ends', () => expect(sentences('Рим', null, 'Готово!', '')).toBe('Рим. Готово!'));

test('it stops by itself when the speech is over', () => {
  const run = (levels: (t: number) => number, until = 40_000) => {
    const ear = new Ear();
    for (let t = 0; t < until; t += 50) {
      const heard = ear.hears(levels(t), t);
      if (heard === 'end' || heard === 'nothing') return [heard, t];
    }
    return null;
  };
  const speech = (from: number, to: number, noise: number) => (t: number) => (t >= from && t < to ? 0.12 : noise);
  const [how, at] = run(speech(1000, 3000, 0.002))!;
  expect(how).toBe('end');
  expect(at).toBeGreaterThan(3900);
  expect(at).toBeLessThan(4800);
  // In a noisy room the noise is not speech, and speech in it is heard.
  expect(run(speech(1000, 3000, 0.03))![0]).toBe('end');
  expect(run(() => 0.002)![0]).toBe('nothing');
  expect(run(() => 0.03)![0]).toBe('nothing');
  // A click is not a word.
  expect(run((t) => (t === 1000 ? 0.5 : 0.002))![0]).toBe('nothing');
  // Whoever goes on speaking is stopped before the limit of the server.
  const long = run((t) => (t < 500 ? 0.002 : 0.1 + 0.05 * Math.sin(t)))!;
  expect(long[0]).toBe('end');
  expect(long[1]).toBeLessThanOrEqual(29_000);
});

test('the sound is a WAV of 16 bits', () => {
  const v = new DataView(wavOf(new Float32Array([0, 1, -1, 2]), 16_000));
  expect(v.byteLength).toBe(52);
  expect(String.fromCharCode(v.getUint8(0), v.getUint8(1), v.getUint8(2), v.getUint8(3))).toBe('RIFF');
  expect(v.getUint32(24, true)).toBe(16_000);
  expect([0, 2, 4, 6].map((i) => v.getInt16(44 + i, true))).toEqual([0, 32767, -32768, 32767]);
});
