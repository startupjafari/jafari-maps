import { expect, it } from 'vitest';
import en from '../i18n/en';
import ru from '../i18n/ru';
import { auditDetails, auditTarget } from './auditDetails';

const text = (d: typeof ru) => ({ words: d.admin.audit, roles: d.auth.roles, bytes: (v: number) => `${v} Б`, date: (v: string) => v, problem: (c: string) => (c === 'too_soon' ? 'Рано.' : undefined) });

it('tells the details of the journal in words and hides nothing unknown', () => {
  expect(auditDetails({ kind: 'download', target: 'a.jmp' }, text(ru))).toBe('Вид: загрузка; Что: a.jmp');
  expect(auditDetails({ hosts: ['a.kz', 'b.kz'], internal: false, license: 'CC0-1.0' }, text(ru))).toBe('Адреса: a.kz, b.kz; Лицензия: CC0-1.0');
  expect(auditDetails({ version: '261221', from: null, refused: [] }, text(ru))).toBe('Версия: 261221');
  expect(auditDetails({ fields: ['role', 'totp'], role: 'editor', disabled: true }, text(en))).toBe('Changed: role, sign-in with a code; Role: Editor; Disabled');
  expect(auditDetails({ access: { role: 'admin', users: 2 }, bytes: 5 }, text(ru))).toBe('Доступ (Роль: Администратор; Пользователей: 2); Размер: 5 Б');
  expect(auditDetails({ novelty: 7, constructor: 'x' }, text(ru))).toBe('novelty: 7; constructor: x');
  expect(auditDetails({ action: 'source.sync', error: 'too_soon' }, text(ru))).toBe('Действие: Запущено обновление источника; Ошибка: Рано.');
  expect(auditDetails({ error: 'odd' }, text(ru))).toBe('Ошибка: odd');
  expect(auditDetails({ enabled: false, every: null }, text(ru))).toBe('Выключен');
  expect(auditDetails({ enabled: true }, text(ru))).toBe('Включён');
});

it('names what was changed, except by an inner id', () => {
  expect(auditTarget('usgs-earthquakes')).toBe('usgs-earthquakes');
  expect(auditTarget('1c7befe0725c16defc84638a8acd60c4')).toBe('');
  expect(auditTarget(null)).toBe('');
});
