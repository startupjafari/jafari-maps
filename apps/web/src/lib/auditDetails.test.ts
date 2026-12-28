import { readdirSync, readFileSync } from 'node:fs';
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

it('tells about rules, devices and tracks', () => {
  expect(auditDetails({ kinds: ['fire', 'flood'], severity: 'critical', area: 'polygon', enabled: true }, text(ru))).toBe('События: тепловые точки, паводки; Наименьший уровень: критическое; Где: область; Включён');
  expect(auditDetails({ points: 120, rejected: 3 }, text(en))).toBe('Points accepted: 120; Points not accepted: 3');
  // The same key is a version in the entry about a dataset and a time in the one about a track.
  expect(auditDetails({ from: '2026-12-25T04:00:00Z', to: '2026-12-25T05:00:00Z' }, text(ru))).toBe('С: 2026-12-25T04:00:00Z; По: 2026-12-25T05:00:00Z');
  expect(auditDetails({ from: '261214' }, text(ru))).toBe('Прежняя версия: 261214');
});

it('has words for every action the server writes', () => {
  const root = '../../crates/maps-server/src';
  const code = readdirSync(root, { recursive: true, encoding: 'utf8' })
    .filter((f) => f.endsWith('.rs') && !/(^|\/)tests(\/|\.rs$)/.test(f))
    // The tests of a module are at its end.
    .map((f) => readFileSync(`${root}/${f}`, 'utf8').split('#[cfg(test)]')[0]!)
    .join('\n');
  const about = 'alert|backup|data|dataset|device|directory|key|keys|layer|login|org|password|source|theme|totp|track|updates|user|watch';
  const actions = new Set([...code.matchAll(new RegExp(`"((?:${about})(?:\\.[a-z_]+)+)"`, 'g'))].map((m) => m[1]!).filter((a) => !a.endsWith('.json')));
  // Any other name given straight to an entry.
  for (const m of code.matchAll(/(?:\.event|AuditEvent::system)\(\s*"([a-z_.]+)"/g)) actions.add(m[1]!);
  expect(actions.size).toBeGreaterThan(50);
  expect([...actions].filter((a) => !Object.hasOwn(ru.admin.audit.actions, a))).toEqual([]);
});

it('names what was changed, except by an inner id', () => {
  expect(auditTarget('usgs-earthquakes')).toBe('usgs-earthquakes');
  expect(auditTarget('1c7befe0725c16defc84638a8acd60c4')).toBe('');
  expect(auditTarget(null)).toBe('');
});
