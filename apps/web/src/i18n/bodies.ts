import type { Language } from '@jafari/maps';

/** Another world beside the one on the map: the only words of other bodies that the map of the Earth has. */
export const bodiesDict: Record<
  Language,
  {
    names: Record<string, string>;
    /** What a press on the ball does. */
    go: Record<string, string>;
    /** Said once, when the ball is seen for the first time. */
    hint: Record<string, string>;
    /** What of the ball is true and what is not; `real`: it hangs where it really stands. */
    drawn: string;
    real: string;
    onWay: Record<string, string>;
    failed: string;
    close: string;
    sides: Record<'n' | 's' | 'e' | 'w', string>;
  }
> = {
  kk: {
    names: { earth: 'Жер', moon: 'Ай' },
    go: { earth: 'Жерге ұшу', moon: 'Айға ұшу' },
    hint: { earth: 'Жерге ұшу үшін оны басыңыз.', moon: 'Айға ұшу үшін оны басыңыз.' },
    drawn: 'Өлшемі мен қашықтығы шартты, фазасы шынайы.',
    real: 'Өлшемі, орны және фазасы шынайы.',
    onWay: { earth: 'Жерге ұшып барамыз', moon: 'Айға ұшып барамыз' },
    failed: 'Ұшу мүмкін болмады',
    close: 'Түсінікті',
    sides: { n: 'с.\u00A0е.', s: 'о.\u00A0е.', e: 'ш.\u00A0б.', w: 'б.\u00A0б.' },
  },
  ru: {
    names: { earth: 'Земля', moon: 'Луна' },
    go: { earth: 'Перелететь к Земле', moon: 'Перелететь к Луне' },
    hint: { earth: 'Нажмите на Землю, чтобы перелететь к ней.', moon: 'Нажмите на Луну, чтобы перелететь к ней.' },
    drawn: 'Размер и расстояние условные, фаза настоящая.',
    real: 'Размер, место и фаза настоящие.',
    onWay: { earth: 'Летим к Земле', moon: 'Летим к Луне' },
    failed: 'Перелететь не удалось',
    close: 'Понятно',
    sides: { n: 'с.\u00A0ш.', s: 'ю.\u00A0ш.', e: 'в.\u00A0д.', w: 'з.\u00A0д.' },
  },
  en: {
    names: { earth: 'Earth', moon: 'Moon' },
    go: { earth: 'Fly to the Earth', moon: 'Fly to the Moon' },
    hint: { earth: 'Press the Earth to fly to it.', moon: 'Press the Moon to fly to it.' },
    drawn: 'Its size and distance are not to scale, its phase is real.',
    real: 'Its size, place and phase are real.',
    onWay: { earth: 'Flying to the Earth', moon: 'Flying to the Moon' },
    failed: 'The flight did not work',
    close: 'Got it',
    sides: { n: 'N', s: 'S', e: 'E', w: 'W' },
  },
};
