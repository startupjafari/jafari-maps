import { expect, it, vi } from 'vitest';
import { bareLake } from './facts';
import { type NearAsk, readNearText } from './near-words';

vi.hoisted(() => Object.assign(globalThis, { matchMedia: () => ({ matches: false, addEventListener() {} }) }));

const place = (w: { in: string; name?: string }) => (w.in === 'place' ? `=${w.name}` : w.in);
const short = (a: NearAsk | null): string => {
  if (!a) return '-';
  switch (a.is) {
    case 'this': return 'this';
    case 'round': return `round ${place(a.where)}`;
    case 'count': return `count ${a.kind} ${place(a.where)}`;
    case 'way': return `way ${a.kinds.join('+')} ${a.from ?? ''}>${a.to ?? ''}`;
    case 'like': return `like ${a.kind} ${a.traits.join('+')} ${place(a.where)}`;
    case 'find': return [`find ${a.kind} ${place(a.where)}`, a.open, a.beside && `by:${a.beside.kind}${a.beside.inside ? '!' : ''}`, a.cuisine, ...a.lacks, a.q && `q:${a.q}`].filter(Boolean).join(' ');
  }
};

it.each([
  ['ближайшая аптека', 'find pharmacy here'],
  ['Где ближайшая аптека?', 'find pharmacy here'],
  ['ближайший банкомат', 'find atm here'],
  ['где тут заправка рядом', 'find fuel here'],
  ['найди АЗС рядом со мной', 'find fuel me'],
  ['аптека рядом со мной', 'find pharmacy me'],
  ['аптеки в Алматы', 'find pharmacy =Алматы'],
  ['где поесть в Астане', 'find food =Астана'],
  ['ближайшая больница к Байтереку', 'find hospital =Байтереку'],
  ['круглосуточная аптека в Караганде', 'find pharmacy =Караганда always'],
  ['Что открыто сейчас?', 'find null here now'],
  ['что сейчас открыто рядом', 'find null here now'],
  ['какие кафе открыты сейчас', 'find cafe here now'],
  ['кафе с Wi-Fi у парка', 'find cafe here by:park wifi'],
  ['кафе рядом с парком в Алматы', 'find cafe =Алматы by:park'],
  ['кафе у парка Горького', 'find cafe =парка Горького'],
  ['недорогая гостиница возле вокзала', 'find hotel here by:railway price'],
  ['итальянский ресторан рядом', 'find restaurant here italian'],
  ['где поесть суши', 'find food here sushi'],
  ['ресторан с парковкой в Шымкенте', 'find restaurant =Шымкент by:parking'],
  ['что рядом со мной', 'round me'],
  ['что вокруг?', 'round here'],
  ['что находится рядом с Медеу', 'round =Медеу'],
  ['маршрут из Алматы в Астану с заправками по пути', 'way fuel Алматы>Астана'],
  ['маршрут из Алматы в Астану с заправками', 'way fuel Алматы>Астана'],
  ['заправки и гостиницы по пути из Алматы в Балхаш', 'way fuel+hotel Алматы>Балхаш'],
  ['где поесть по дороге', 'way food >'],
  ['сколько школ в этом районе', 'count school district'],
  ['Сколько аптек в Шымкенте?', 'count pharmacy =Шымкент'],
  ['сколько школ в Алмалинском районе', 'count school =Алмалинском районе'],
  ['сколько кафе в выделенной области', 'count cafe drawn'],
  ['аптеки в выделенной области', 'find pharmacy drawn'],
  ['озеро с островом у гор', 'like lake island+mountains here'],
  ['высокогорное озеро рядом', 'like lake high here'],
  ['самое большое озеро в Казахстане', 'like lake big =Казахстан'],
  ['что это?', 'this'],
  ['Что это за здание?', 'this'],
  ['ближайший Магнум', 'find null here q:Магнум'],
  ['банкомат Kaspi рядом', 'find atm here q:Kaspi'],
  ['туалет', 'find toilet here'],
  // Қазақша
  ['ең жақын дәріхана', 'find pharmacy here'],
  ['ең жақын дәріхана қайда?', 'find pharmacy here'],
  ['Алматыдағы дәріханалар', 'find pharmacy =Алматы'],
  ['маған жақын банкомат', 'find atm me'],
  ['қазір не ашық?', 'find null here now'],
  ['саябақ жанындағы кафе', 'find cafe here by:park'],
  ['осы ауданда қанша мектеп бар', 'count school district'],
  ['Астанада қанша мектеп бар?', 'count school =Астана'],
  ['Алматыдан Астанаға жолда жанармай', 'way fuel Алматы>Астана'],
  ['маңайда не бар?', 'round here'],
  ['тау арасындағы көл', 'like lake mountains here'],
  ['бұл не?', 'this'],
  // English
  ['nearest pharmacy', 'find pharmacy here'],
  ['where is the nearest ATM?', 'find atm here'],
  ['gas stations near me', 'find fuel me'],
  ['cafes in Paris', 'find cafe =Paris'],
  ["what's open now?", 'find null here now'],
  ['cafe with wifi near a park', 'find cafe here by:park wifi'],
  ['hotels on the way from Almaty to Astana', 'way hotel Almaty>Astana'],
  ['route from Almaty to Astana with gas stations', 'way fuel Almaty>Astana'],
  ['how many schools are in this district', 'count school district'],
  ['how many hospitals in London?', 'count hospital =London'],
  ["what's around me", 'round me'],
  ['what is this?', 'this'],
  ['a lake with an island near the mountains', 'like lake island+mountains here'],
])('%s', (text, want) => expect(short(readNearText(text))).toBe(want));

it.each([
  // Of other kinds of requests.
  'где лучше открыть аптеку в Алматы', 'не хватает аптек в Астане', 'сколько людей живёт в Астане', 'сколько ехать от Алматы до Астаны', 'маршрут из Алматы в Астану', 'покажи озеро Балхаш', 'где находится парк Горького',
  'пожары рядом', 'ближайшие землетрясения', 'погода рядом со мной', 'сообщи, если рядом с филиалами будет пожар', 'что это за место Тувалу', 'покажи аэропорты', 'сколько аэропортов в Казахстане', 'камеры в Париже', 'what is this city famous for',
  'распланируй день в Алматы', 'сколько стоит биткоин', 'book me a hotel', 'расскажи про Алматы', 'Алматы туралы айт', 'сколько филиалов в Алматы', 'ближе', 'поближе', 'открой карту', 'что ты умеешь', 'что нового',
])('leaves alone: %s', (text) => expect(short(readNearText(text))).toBe('-'));

it('one lake under several spellings', () => {
  expect(['Alaköl', 'Alakol', 'Lake Alakol', "Alakol'"].map(bareLake)).toEqual(['alakol', 'alakol', 'alakol', 'alakol']);
  expect(bareLake('Lake Tahoe')).toBe(bareLake('Tahoe'));
  expect(bareLake('Байкал')).not.toBe(bareLake('Baikal'));
});
