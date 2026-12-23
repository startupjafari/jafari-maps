import { describe, expect, it } from 'vitest';
import { isOlder, obstacle, type Preview } from './datacenter';

const preview = (o: Partial<Preview> = {}, by: string | null = 'Jafari Maps') =>
  ({ info: { trusted_by: by }, installable: true, error: null, older: false, disk: { need: 10, free: 100 }, layers: [], ...o }) as unknown as Preview;
const layer = (o: object) => ({ source: 'a', installed: 3, incoming: 4, base: 3, added: 1, changed: 0, removed: 0, older: false, error: null, ...o });

describe('what stops an installation', () => {
  it('nothing, when all is well', () => expect(obstacle(preview())).toBeNull());
  it('an unknown signature first of all', () => expect(obstacle(preview({ error: 'wrong_base' }, null))).toBe('untrusted'));
  it('room, a wrong base, a layer', () => {
    expect(obstacle(preview({ disk: { need: 101, free: 100 } }))).toBe('no_space');
    expect(obstacle(preview({ installable: false, error: 'needs_base' }))).toBe('needs_base');
    expect(obstacle(preview({ installable: false, layers: [layer({ error: 'wrong_base' })] }))).toBe('wrong_base');
    expect(obstacle(preview({ installable: false }))).toBe('unknown');
  });
  it('an older version is a choice, not an obstacle', () => {
    for (const p of [preview({ older: true, installable: false }), preview({ error: 'older', installable: false }), preview({ layers: [layer({ older: true })], installable: false })]) {
      expect(isOlder(p)).toBe(true);
      expect(obstacle(p)).toBeNull();
    }
  });
});
