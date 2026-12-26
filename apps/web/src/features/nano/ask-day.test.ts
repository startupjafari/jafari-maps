import { describe, expect, it } from 'vitest';
import { type DayAsk, readDayText } from './day-words';
import requests from './requests.json';

const NOTHING: Partial<DayAsk> = { start: null, back: false, stay: null, leave: null, until: null, day: null, profile: 'car' };
const NAMES = ['Алматы', 'Талгар', 'Каскелен', 'Конаев'];

describe('requests to visit many places', () => {
  it.each<[string, Partial<DayAsk>]>([
    ['объедь эти 8 точек за день', { from: 'table', filter: '' }],
    ['Объедь все филиалы в Алматы', { from: 'table', filter: 'филиалы в Алматы' }],
    ['Объедь филиалы с выручкой больше 5 млн завтра, выезд в 8:30, по 20 минут на точку', { from: 'table', filter: 'филиалы с выручкой больше 5 млн', leave: 510, stay: 20, day: { ahead: 1 } }],
    ['Как лучше объехать Алматы, Талгар, Каскелен и Конаев, начать из Алматы, выезд в 9:00, по 30 минут на точку', { from: 'names', names: NAMES, start: 'Алматы', leave: 540, stay: 30 }],
    ['Как лучше объехать Алматы, Талгар, Каскелен и Конаев и вернуться в начало', { from: 'names', names: NAMES, back: true }],
    ['объехать Алматы, Талгар, Каскелен, Конаев, не возвращаться', { names: NAMES, back: false }],
    ['Объезд: Талгар, Каскелен, Конаев из Алматы с 9 до 18, вернуться в Алматы', { names: ['Талгар', 'Каскелен', 'Конаев'], start: 'Алматы', back: true, leave: 540, until: 1080 }],
    ['В каком порядке посетить Берлин, Потсдам и Лейпциг?', { names: ['Берлин', 'Потсдам', 'Лейпциг'] }],
    ['Объедь Абая 10, Сатпаева 22, Достык 97 в Алматы, по полчаса, вернуться к 17:00', { names: ['Абая 10', 'Сатпаева 22', 'Достык 97'], town: 'Алматы', stay: 30, until: 1020, back: true }],
    ['Объедь мои места в субботу', { from: 'saved', day: { week: 6 } }],
    ['Развези заказы по адресам на грузовике, стоянка 15 минут', { from: 'table', stay: 15, profile: 'truck' }],
    ['объехать эти города за один день', { from: 'these' }],
    ['объедь все точки, по часу на каждую, без возврата', { from: 'table', filter: '', stay: 60 }],
    ['Осы 8 нүктені бір күнде аралап шық', { from: 'table', filter: '' }],
    ['Алматы, Талғар, Қаскелең және Қонаевты аралап шығу керек, Алматыдан бастап, сағат 9-да шығамыз', { from: 'names', names: ['Алматы', 'Талғар', 'Қаскелең', 'Қонаевты'], start: 'Алматы', leave: 540 }],
    ['Филиалдарды қай ретпен аралап шығу керек, әр нүктеде 20 минут, қайтып келу', { from: 'table', stay: 20, back: true }],
    ['Visit these 8 points in one day', { from: 'table', filter: '' }],
    ['What is the best order to visit Almaty, Talgar, Kaskelen and Konaev, starting from Almaty, leave at 9am, 30 minutes each, and return to the start', { names: ['Almaty', 'Talgar', 'Kaskelen', 'Konaev'], start: 'Almaty', leave: 540, stay: 30, back: true }],
    ['Visit all branches in Almaty in one day, back by 6 pm', { from: 'table', filter: 'branches in Almaty', until: 1080, back: true }],
    ['best order for Berlin, Potsdam and Leipzig, one way', { names: ['Berlin', 'Potsdam', 'Leipzig'], back: false }],
  ])('%s', (text, want) => expect(readDayText(text, false)).toMatchObject({ ...NOTHING, ...want }));

  it('leaves other requests to the others', () => {
    const others = [
      'Маршрут из Алматы в Астану', 'Проложи маршрут Алматы — Талгар — Конаев', 'Объехать Байкал', 'объехать весь мир', 'Построй маршрут в объезд пробок', 'объезд ремонта на Абая',
      'Экскурсия по Парижу', 'Покажи филиалы в Алматы', 'топ-5 филиалов по выручке', 'Сравни Алматы и Астану', 'Жапонияны аралат', 'Take me on a tour of Japan', 'Where to open a pharmacy in Almaty?',
      'Какой день был самым жарким?', 'How far is Almaty from Astana', 'Можно ли обойти озеро Иссык-Куль пешком', 'Что посмотреть в Риме за день', 'Погода в Алматы на день', 'сколько ехать от Алматы до Талгара',
    ];
    for (const text of [...others, ...requests.map((r) => r.text)]) expect([text, readDayText(text, false)]).toEqual([text, null]);
  });
});
