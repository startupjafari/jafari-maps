import { act, cleanup, render, screen } from '@testing-library/react';
import { Toaster } from '@jafari/maps-ui';
import { createElement } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { FileError } from '../../lib/geofiles';

vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {} }));
const { openFiles } = await import('./actions');
const { loadLanguage } = await import('../../i18n');
const { settings } = await import('../../lib/settings');

vi.mock('./layers', () => ({
  importFile: async (f: File) => {
    if (f.name.startsWith('bad')) throw new FileError('broken');
    return { id: f.name, data: null };
  },
}));
vi.mock('../../map/controller', () => ({ framing: () => 0, mapState: { get: () => ({ map: null }) } }));

const file = (name: string) => new File(['{}'], name);
beforeEach(() => {
  // jsdom has no top layer.
  Object.assign(HTMLElement.prototype, { showPopover() {}, hidePopover() {} });
  const matches = Element.prototype.matches;
  vi.spyOn(Element.prototype, 'matches').mockImplementation(function (this: Element, s: string) {
    return s !== ':popover-open' && matches.call(this, s);
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it('takes the words about the last file away when the next one is opened', async () => {
  await loadLanguage(settings.get().language);
  render(createElement(Toaster, { closeLabel: 'x' }));
  await act(() => openFiles([file('bad.geojson')]));
  expect(screen.getByRole('status', { hidden: true }).textContent).not.toBe('');
  await act(() => openFiles([file('ok.geojson')]));
  expect(screen.getByRole('status', { hidden: true }).textContent).toBe('');
  // Of files opened together every failure is told, whichever came last.
  await act(() => openFiles([file('bad.geojson'), file('ok.geojson')]));
  expect(screen.getByRole('status', { hidden: true }).textContent).not.toBe('');
});
