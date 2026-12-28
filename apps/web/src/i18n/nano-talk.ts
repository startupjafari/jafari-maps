import type { Language } from '@jafari/maps';

const ru = {
  noFilm: 'Сначала попросите что-нибудь показать, а потом сохраните это как видео.',
  nothing: 'Повторять пока нечего. Скажите, что показать.',
  withWhat: 'С чем сравнить? Сначала назовите одно место, например «лети в Рим».',
  where: 'Не знаю, о каком месте речь. Назовите его, например «погода в Риме».',
  last: 'Это было последнее место показа.',
  first: 'Это первое место показа.',
  nearest: 'Ближе уже нельзя.',
  farthest: 'Дальше уже нельзя: видна вся планета.',
  at: (when: string) => `Прогноз на ${when}`,
};
export type TalkDict = typeof ru;

const kk: TalkDict = {
  noFilm: 'Алдымен бірдеңе көрсетуді сұраңыз, содан кейін оны бейне етіп сақтаңыз.',
  nothing: 'Әзірге қайталайтын ештеңе жоқ. Не көрсетейін?',
  withWhat: 'Немен салыстырайын? Алдымен бір жерді атаңыз, мысалы «Римге ұш».',
  where: 'Қай жер туралы екенін білмеймін. Атын айтыңыз, мысалы «Римдегі ауа райы».',
  last: 'Бұл көрсетудегі соңғы жер еді.',
  first: 'Бұл көрсетудегі бірінші жер.',
  nearest: 'Бұдан жақын келу мүмкін емес.',
  farthest: 'Бұдан алыстау мүмкін емес: бүкіл планета көрініп тұр.',
  at: (when) => `Болжам: ${when}`,
};

const en: TalkDict = {
  noFilm: 'First ask for something to be shown, then save it as a video.',
  nothing: 'There is nothing to repeat yet. Tell me what to show.',
  withWhat: 'Compare with what? Name one place first, for example “fly to Rome”.',
  where: 'I do not know which place you mean. Name it, for example “weather in Rome”.',
  last: 'That was the last place of the show.',
  first: 'This is the first place of the show.',
  nearest: 'It does not get any closer.',
  farthest: 'It does not get any farther: the whole planet is in view.',
  at: (when) => `Forecast for ${when}`,
};

export const talkDict: Record<Language, TalkDict> = { ru, kk, en };
