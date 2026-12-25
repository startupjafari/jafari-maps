/** The profile of a measured line; the words it shares with the profile of a route are in `route`. */
const ru = {
  steepest: 'Макс. уклон',
  percent: '\u00A0%',
  over: (s: string) => `Уклон — средний на самом крутом участке в ${s}, вверх или вниз.`,
  short: 'Уклон считается на участке от 200 м, здесь такого нет.',
  sparse: (s: string) => `Линия длинная, поэтому высоты взяты через каждые ${s}: подъёмы и спуски между ними не учтены.`,
  noTerrain: 'В этой карте нет высот, поэтому профиль построить нельзя. Он появится, когда администратор установит карту с рельефом.',
  unknown: 'Высоты вдоль этой линии неизвестны: здесь у карты нет рельефа.',
  loading: 'Узнаём высоты вдоль линии',
};
export type ProfileDict = typeof ru;

const kk: ProfileDict = {
  steepest: 'Ең тік еңіс',
  percent: '\u00A0%',
  over: (s) => `Еңіс — ${s} ұзындықтағы ең тік бөліктің орташа мәні, өрге немесе ылдиға.`,
  short: 'Еңіс кемінде 200 м бөлікте есептеледі, мұнда ондай бөлік жоқ.',
  sparse: (s) => `Сызық ұзын, сондықтан биіктіктер әр ${s} сайын алынды: олардың арасындағы өрлер мен ылдилар ескерілмеген.`,
  noTerrain: 'Бұл картада биіктіктер жоқ, сондықтан профиль құру мүмкін емес. Әкімші жер бедері бар картаны орнатқанда ол пайда болады.',
  unknown: 'Бұл сызық бойындағы биіктіктер белгісіз: мұнда картаның жер бедері жоқ.',
  loading: 'Сызық бойындағы биіктіктер анықталуда',
};

const en: ProfileDict = {
  steepest: 'Steepest slope',
  percent: '%',
  over: (s) => `The slope is the average over the steepest stretch of ${s}, up or down.`,
  short: 'A slope is counted over at least 200 m, and there is no such stretch here.',
  sparse: (s) => `The line is long, so heights are taken every ${s}: climbs and descents in between are not counted.`,
  noTerrain: 'This map has no elevation, so there is no profile to draw. It will appear when an administrator installs a map with terrain.',
  unknown: 'Elevation along this line is unknown: the map has no terrain here.',
  loading: 'Finding the elevation along the line',
};

export const profileDict = { kk, ru, en };
