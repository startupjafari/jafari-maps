import { toast } from '@jafari/maps-ui';
import { t as dict } from '../../i18n';
import { explain } from '../../lib/errors';
import { boundsOf } from '../../lib/geo';
import { eachPoint, FileError, LIMITS } from '../../lib/geofiles';
import { go } from '../../lib/nav';
import { createStore } from '../../lib/store';
import { mapState } from '../../map/controller';
import { importFile, type UserLayer } from './layers';

export const MB = LIMITS.bytes / 1024 / 1024;
export const placesTab = createStore<{ tab: 'places' | 'layers' }>({ tab: 'places' });

export const fail = (e: unknown) => {
  const p = dict().layers.problems;
  toast(e instanceof FileError ? (e.code === 'too_big' ? p.too_big(MB) : p[e.code]) : explain(e).title, { tone: 'error' });
};

export async function openFiles(files: Iterable<File>) {
  for (const file of files)
    try {
      const l = await importFile(file);
      fitLayer(l);
      placesTab.set({ tab: 'layers' });
      go({ panel: 'places' });
    } catch (e) {
      fail(e);
    }
}
export const fitLayer = (l: UserLayer) => {
  const b = l.data && boundsOf(eachPoint(l.data));
  if (b) mapState.get().map?.fitBounds(b, { padding: 48, maxZoom: 17 });
};
