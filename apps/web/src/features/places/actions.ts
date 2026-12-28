import { toast } from '@jafari/maps-ui';
import { t as dict } from '../../i18n';
import { explain } from '../../lib/errors';
import { boundsOf } from '../../lib/geo';
import { eachPoint, FileError, LIMITS } from '../../lib/geofiles';
import { go, nav } from '../../lib/nav';
import { createStore } from '../../lib/store';
import { framing, mapState } from '../../map/controller';
import { importFile, type UserLayer } from './layers';

export const MB = LIMITS.bytes / 1024 / 1024;
/** When a file was last opened as a layer: the panel shows its half then. */
export const layerOpened = createStore<{ at: number }>({ at: 0 });

export const fail = (e: unknown): (() => void) => {
  const p = dict().layers.problems;
  return toast(e instanceof FileError ? (e.code === 'too_big' ? p.too_big(MB) : p[e.code]) : explain(e).title, { tone: 'error' });
};

const failures: (() => void)[] = [];
export async function openFiles(files: Iterable<File>) {
  // The words about the last files would be read as if they were about these.
  failures.splice(0).forEach((dismiss) => dismiss());
  for (const file of files)
    try {
      const l = await importFile(file);
      fitLayer(l);
      layerOpened.set({ at: Date.now() });
      go({ panel: 'places' });
    } catch (e) {
      failures.push(fail(e));
    }
}
export const fitLayer = (l: UserLayer) => {
  const b = l.data && boundsOf(eachPoint(l.data));
  if (!b) return;
  // The zoom of another body is counted otherwise.
  if (nav.get().body) return void import('../planet/fit').then((m) => m.fitBox(b));
  mapState.get().map?.fitBounds(b, { padding: framing(48), maxZoom: 17 });
};
