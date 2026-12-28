import type { Language } from '@jafari/maps';

/** Requests that are kept and passed on. */
const ru = {
  keep: 'Сохранить просьбу',
  kept: 'Просьба сохранена. Она в пустой строке Jafari Nano.',
  drop: 'Убрать из сохранённых',
  dropped: 'Просьба убрана из сохранённых',
  full: 'Сохранено уже 30 просьб. Удалите одну из них.',
  notKept: 'Браузер не дал сохранить просьбу',
  saved: 'Сохранённые',
  edit: 'Изменить сохранённые',
  finish: 'Готово',
  name: (n: string) => `Название: ${n}`,
  remove: (n: string) => `Удалить: ${n}`,
  share: 'Поделиться просьбой',
  copied: 'Ссылка с просьбой скопирована',
  linked: 'Просьба пришла по ссылке. Прочитайте её и нажмите «Показать».',
};
export type KeepDict = typeof ru;

const kk: KeepDict = {
  keep: 'Өтінішті сақтау',
  kept: 'Өтініш сақталды. Ол Jafari Nano-ның бос жолында тұр.',
  drop: 'Сақталғандардан алып тастау',
  dropped: 'Өтініш сақталғандардан алынды',
  full: '30 өтініш сақталып қойған. Біреуін жойыңыз.',
  notKept: 'Браузер өтінішті сақтауға мүмкіндік бермеді',
  saved: 'Сақталғандар',
  edit: 'Сақталғандарды өзгерту',
  finish: 'Дайын',
  name: (n) => `Атауы: ${n}`,
  remove: (n) => `Жою: ${n}`,
  share: 'Өтінішпен бөлісу',
  copied: 'Өтініші бар сілтеме көшірілді',
  linked: 'Өтініш сілтеме арқылы келді. Оқып шығып, «Көрсету» батырмасын басыңыз.',
};

const en: KeepDict = {
  keep: 'Save the request',
  kept: 'The request is saved. You will find it at the empty line of Jafari Nano.',
  drop: 'Remove from saved',
  dropped: 'The request is no longer saved',
  full: 'There are already 30 saved requests. Delete one of them.',
  notKept: 'The browser did not let the request be saved',
  saved: 'Saved',
  edit: 'Edit saved',
  finish: 'Done',
  name: (n) => `Name: ${n}`,
  remove: (n) => `Delete: ${n}`,
  share: 'Share the request',
  copied: 'The link with the request is copied',
  linked: 'The request came with a link. Read it and press “Show”.',
};

export const keepDict: Record<Language, KeepDict> = { ru, kk, en };
