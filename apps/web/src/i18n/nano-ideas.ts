import type { Language } from '@jafari/maps';

/** What may be asked next: a short label for the button and the request itself. */
const ru = {
  title: 'Что ещё показать',
  place: {
    tomorrow: ['Погода завтра', (p: string) => `Какая погода будет завтра: ${p}`],
    risk: ['Риски сейчас', (p: string) => `Какие риски: ${p}`],
    night: ['Ночью', (p: string) => `${p} ночью`],
    story: ['Рассказ', (p: string) => `Расскажи: ${p}`],
    sunset: ['Рассвет и закат', (p: string) => `Когда закат: ${p}`],
    air: ['Воздух', (p: string) => `Качество воздуха: ${p}`],
  } as Record<Idea, readonly [string, (place: string) => string]>,
  world: { quakes: ['Землетрясения', 'Покажи землетрясения'], storms: ['Ураганы', 'Покажи ураганы'], cold: ['Где холоднее всего', 'Где сейчас холоднее всего?'], night: ['Ночные огни', 'Покажи ночные огни'], launches: ['Запуски ракет', 'Покажи запуски ракет'], wonders: ['Чудеса света', 'Чудеса света'] } as Record<WorldIdea, readonly [string, string]>,
};
export type Idea = 'tomorrow' | 'risk' | 'night' | 'story' | 'sunset' | 'air';
export type WorldIdea = 'quakes' | 'storms' | 'cold' | 'night' | 'launches' | 'wonders';
type IdeasDict = typeof ru;
const kk: IdeasDict = {
  title: 'Тағы не көрсетейін',
  place: {
    tomorrow: ['Ертеңгі ауа райы', (p) => `${p} ертең ауа райы қандай?`],
    risk: ['Қазіргі қауіптер', (p) => `${p} қауіпсіз бе?`],
    night: ['Түнде', (p) => `${p} қаласын түнде көрсет`],
    story: ['Әңгіме', (p) => `${p} туралы айтып берші`],
    sunset: ['Күннің шығуы мен батуы', (p) => `${p} күн қашан батады?`],
    air: ['Ауа сапасы', (p) => `${p} ауа сапасы`],
  },
  world: { quakes: ['Жер сілкіністері', 'Жер сілкіністерін көрсет'], storms: ['Дауылдар', 'Дауылдарды көрсет'], cold: ['Ең суық жер', 'Қазір қай қала ең суық?'], night: ['Түнгі шамдар', 'Түнгі шамдарды көрсет'], launches: ['Зымыран ұшырулары', 'Зымыран ұшыруларын көрсет'], wonders: ['Әлем кереметтері', 'Әлем кереметтері'] },
};
const en: IdeasDict = {
  title: 'What to show next',
  place: {
    tomorrow: ['Weather tomorrow', (p) => `What will the weather be in ${p} tomorrow?`],
    risk: ['Risks now', (p) => `What are the risks in ${p}?`],
    night: ['At night', (p) => `${p} at night`],
    story: ['The story', (p) => `Tell me about ${p}`],
    sunset: ['Sunrise and sunset', (p) => `When is sunset in ${p}?`],
    air: ['Air quality', (p) => `Air quality in ${p}`],
  },
  world: { quakes: ['Earthquakes', 'Show earthquakes'], storms: ['Hurricanes', 'Show hurricanes'], cold: ['The coldest place', 'Where is it coldest right now?'], night: ['Night lights', 'Show night lights'], launches: ['Rocket launches', 'Show rocket launches'], wonders: ['Wonders of the world', 'Wonders of the world'] },
};
export const ideasDict: Record<Language, IdeasDict> = { ru, kk, en };
