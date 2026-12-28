import { afterEach, expect, it, vi } from 'vitest';
import { newId } from './id';

vi.mock('../i18n', () => ({ t: () => ({ app: { copied: 'ok', copyFailed: 'no' }, object: {} }) }));
const said: string[] = [];
vi.mock('@jafari/maps-ui', () => ({ toast: (s: string) => said.push(s) }));
const { copy } = await import('./share');

afterEach(() => void (said.length = 0));

// jsdom, like a page over plain HTTP, has no clipboard.
it('copies and makes ids without a secure connection', async () => {
  expect(navigator.clipboard).toBeUndefined();
  let copied = '';
  document.execCommand = () => ((copied = (document.activeElement as HTMLTextAreaElement).value), true);
  await copy('43.2, 76.9');
  expect([copied, said]).toEqual(['43.2, 76.9', ['ok']]);
  expect(document.querySelector('textarea')).toBeNull();
  document.execCommand = () => false;
  await copy('x');
  expect(said.at(-1)).toBe('no');
  expect(newId()).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  expect(newId()).not.toBe(newId());
});
