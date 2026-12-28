import { expect, it, vi } from 'vitest';
import { mindDict } from '../../i18n/nano-mind';
import { REASONS, RECORDS } from './known';
import { readQuestionText } from './questions';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

it.each([
    ['Почему Мёртвое море такое солёное?', 'deadsea'],
    ['Өлі теңіз неге сонша тұзды?', 'deadsea'],
    ['Why is the Dead Sea so salty?', 'deadsea'],
    ['Почему в Антарктиде холоднее, чем в Арктике?', 'antarctic'],
    ['Антарктида неге Арктикадан суық?', 'antarctic'],
    ['Why is Antarctica colder than the Arctic?', 'antarctic'],
    ['Почему Байкал такой глубокий?', 'baikal'],
    ['Байкал неге сонша терең?', 'baikal'],
    ['Why is Lake Baikal so deep?', 'baikal'],
    ['Почему высыхает Аральское море?', 'aral'],
    ['Арал теңізі неге тартылып кетті?', 'aral'],
    ['Why did the Aral Sea dry up?', 'aral'],
    ['Почему листья осенью желтеют?', 'leaves'],
    ['Күзде жапырақтар неге сарғаяды?', 'leaves'],
    ['Why do leaves turn yellow in autumn?', 'leaves'],
    ['Почему бывает затмение Солнца?', 'eclipse'],
    ['Күн неге тұтылады?', 'eclipse'],
    ['What causes a solar eclipse?', 'eclipse'],
    ['Почему в горах холоднее, чем внизу?', 'heights'],
    ['Тауда неге төменге қарағанда суық?', 'heights'],
    ['Why is it colder up in the mountains than below?', 'heights'],
    ['Откуда берётся роса?', 'dew'],
    ['Шық қайдан пайда болады?', 'dew'],
    ['Where does dew come from?', 'dew'],
    ['Почему бывает радуга?', 'rainbow'],
    ['Кемпірқосақ неге пайда болады?', 'rainbow'],
    ['Why do rainbows appear?', 'rainbow'],
    ['Что такое муссон?', 'monsoon'],
    ['Муссон деген не?', 'monsoon'],
    ['What is a monsoon?', 'monsoon'],
    ['Почему на экваторе жарко?', 'equator'],
    ['Экваторда неге ыстық?', 'equator'],
    ['Why is it hot at the equator?', 'equator'],
    ['Почему у Земли есть магнитное поле?', 'magnet'],
    ['Жердің магнит өрісі неге бар?', 'magnet'],
    ['Why does the Earth have a magnetic field?', 'magnet'],
    ['Почему бывает смог в городах зимой?', 'smog'],
    ['Қыста қалада неге смог болады?', 'smog'],
    ['Why is there smog in cities in winter?', 'smog'],
    ['Что такое торнадо?', 'tornado'],
    ['Торнадо деген не?', 'tornado'],
    ['What is a tornado?', 'tornado'],
    ['Почему лёд не тонет в воде?', 'floats'],
    ['Мұз неге суға батпайды?', 'floats'],
    ['Why does ice float on water?', 'floats'],
    ['Какая самая длинная горная цепь на суше?', 'r_chain'],
    ['Құрлықтағы ең ұзын тау тізбегі қайсы?', 'r_chain'],
    ['What is the longest mountain range on land?', 'r_chain'],
    ['Какая самая большая пустыня в мире вместе с полярными?', 'r_desert'],
    ['Полярлықтарды қосқанда әлемдегі ең үлкен шөл қайсы?', 'r_desert'],
    ['What is the largest desert in the world, polar ones included?', 'r_desert'],
    ['Какой океан самый большой?', 'r_ocean'],
    ['Ең үлкен мұхит қайсы?', 'r_ocean'],
    ['Which ocean is the largest?', 'r_ocean'],
    ['Какая планета ближе всего к Солнцу?', 'r_near'],
    ['Күнге ең жақын планета қайсы?', 'r_near'],
    ['Which planet is closest to the Sun?', 'r_near'],
    ['Самая длинная река в мире', 'r_river'],
    ['Ең терең көл', 'r_deeplake'],
    ['What is the biggest lake?', 'r_lake'],
    ['Почему извергаются вулканы?', 'volcano'],
    ['Қар көшкіні неге болады?', 'avalanche'],
    ['Почему бывают сели?', 'mudflow'],
    ['Каспий теңіз бе әлде көл ме?', 'caspian'],
    ['Is the Caspian Sea a lake?', 'caspian'],
    ['Зачем нужны часовые пояса?', 'zones'],
])('%s', (text, id) => expect(readQuestionText(text)).toEqual({ is: 'why', id }));

it.each(['Самая большая страна в мире', 'Самые высокие горы мира', 'Самое большое озеро Африки', 'Покажи Байкал', 'Погода на Аральском море', 'Какие сейчас волны жары в Испании', 'Как зовут мою соседку?', 'Почему кошки мурлычут?'])('no ready words: %s', (text) => {
  const q = readQuestionText(text);
  expect(q?.is === 'why' && q.id).toBeFalsy();
});

it('is told in three languages', () => {
  for (const [id] of [...REASONS, ...RECORDS])
    for (const lang of ['ru', 'kk', 'en'] as const) {
      const [title, text] = mindDict[lang].explain[id];
      expect(title.length, id).toBeLessThan(60);
      expect(text, id).toMatch(/^.{60,}\.$/);
    }
});
