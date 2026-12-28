import { expect, it } from 'vitest';
import { parseHours } from './hours';
import { offsetsAt, openAt } from './zones';

it('is open by the clock of the place, not of the one who looks', () => {
  // 28 December 2026, Monday, 10:00 UTC: 11:00 in Berlin, 5:00 in New York, 19:00 in Tokyo.
  const now = new Date('2026-12-28T10:00:00Z');
  const open = (land: string, at: [number, number]) => openAt(parseHours('Mo-Fr 09:00-18:00'), offsetsAt([land], at, now), now)?.is;
  expect([open('DE', [13.4, 52.5]), open('US', [-74, 40.7]), open('JP', [139.7, 35.7]), open('KZ', [71.4, 51.1])]).toEqual(['open', 'closed', 'closed', 'open']);
});
