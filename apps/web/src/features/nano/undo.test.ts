import { beforeEach, expect, it } from 'vitest';
import { did, during, forgetSteps, undoLast } from './undo';

beforeEach(forgetSteps);
const log: string[] = [];
const step = (what: string) => ({ what, undo: () => void log.push(what) });

it('what one request did is taken back at once, the last first', async () => {
  log.length = 0;
  const end = during('morning');
  did(step('a'));
  did(step('b'));
  end();
  did(step('button'));
  expect(await undoLast()).toBe('button');
  expect(await undoLast()).toBe('morning');
  expect(log).toEqual(['button', 'b', 'a']);
  expect(await undoLast()).toBeNull();
});
it('a request that changed nothing is not a step', async () => {
  during('question')();
  expect(await undoLast()).toBeNull();
});
it('a request left for another does not end the other', async () => {
  const first = during('one');
  const second = during('two');
  first();
  did(step('x'));
  second();
  expect(await undoLast()).toBe('two');
});
