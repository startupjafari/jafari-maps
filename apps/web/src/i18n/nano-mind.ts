import type { Language } from '@jafari/maps';
import type { Kind } from '../features/nano/names';

type Called = Kind | 'country' | 'city' | 'falls' | 'oblast' | 'spaceport';
const ru = {
  which: 'Что вы имели в виду?',
  /** What the place is, beside its name. */
  kinds: {
    country: 'страна', city: 'город', oblast: 'область', falls: 'водопад', spaceport: 'космодром', continent: 'часть света', ocean: 'океан', sea: 'море', lake: 'озеро', mountains: 'горы', desert: 'пустыня', region: 'край или область', state: 'штат', islands: 'остров',
  } as Record<Called, string>,
  way: ['Маршрут', 'на машине'] as readonly [string, string],
  versus: ['Сравнить', 'рядом, в цифрах'] as readonly [string, string],
  both: ['Показать оба места', 'одно за другим'] as readonly [string, string],
  next: (what: string) => `Дальше: ${what}`,
};
export type MindDict = typeof ru;

const kk: MindDict = {
  which: 'Нені айтқыңыз келді?',
  kinds: {
    country: 'ел', city: 'қала', oblast: 'облыс', falls: 'сарқырама', spaceport: 'ғарыш айлағы', continent: 'дүние бөлігі', ocean: 'мұхит', sea: 'теңіз', lake: 'көл', mountains: 'таулар', desert: 'шөл', region: 'өлке немесе облыс', state: 'штат', islands: 'арал',
  },
  way: ['Маршрут', 'көлікпен'],
  versus: ['Салыстыру', 'қатар, сандармен'],
  both: ['Екі жерді де көрсету', 'бірінен соң бірі'],
  next: (what) => `Келесі: ${what}`,
};

const en: MindDict = {
  which: 'Which one do you mean?',
  kinds: {
    country: 'country', city: 'city', oblast: 'region', falls: 'waterfall', spaceport: 'spaceport', continent: 'part of the world', ocean: 'ocean', sea: 'sea', lake: 'lake', mountains: 'mountains', desert: 'desert', region: 'region', state: 'state', islands: 'island',
  },
  way: ['Route', 'by car'],
  versus: ['Compare', 'side by side, in numbers'],
  both: ['Show both places', 'one after the other'],
  next: (what) => `Next: ${what}`,
};

export const mindDict: Record<Language, MindDict> = { ru, kk, en };
