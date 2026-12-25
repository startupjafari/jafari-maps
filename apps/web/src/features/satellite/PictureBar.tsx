import { IconButton } from '@jafari/maps-ui';
import { ChevronRight, EyeOff, Satellite } from 'lucide-react';
import { useLang } from '../../i18n';
import { pictureDate, satelliteDict } from '../../i18n/satellite';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { go, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';
import { showOnly } from '../layers/store';
import { seenFrom } from './days';
import { seenAt, useCentre, useDay, useDays, usePictures } from './store';

/** Of what day the picture is, whatever sheet is open: it is not a view of today. */
export function PictureBar() {
  const on = usePictures();
  const open = useNav((n) => n.panel === 'satellite');
  const top = on.at(-1);
  return top && !open ? <Bar key={top.id} layer={top} on={on} /> : null;
}

function Bar({ layer: l, on }: { layer: CatalogLayer; on: CatalogLayer[] }) {
  const lang = useLang();
  const c = satelliteDict[lang];
  const at = useCentre();
  const day = useDay(l);
  const seen = seenAt(l, day, at, useDays(l, at));
  const far = useStore(cameraStore, (x) => x.zoom < seenFrom(l.raster!));
  const name = nameOf(l.names, lang, l.id);
  const say = (ms: number) => pictureDate(lang, ms, l.raster!.dated);
  const text = far
    ? c.far
    : !seen
      ? ''
      : { loading: () => c.looking, failed: () => c.failed, outside: () => c.outside, nothing: () => c.nothing, later: () => (seen.is === 'later' ? c.later(say(seen.first.at)) : ''), whole: () => (seen.is === 'whole' ? `${c.shownAll} ${say(seen.at)}` : ''), day: () => (seen.is === 'day' ? `${l.raster!.dated === 'day' ? c.shown : c.shownAll} ${say(seen.day.at)}` : '') }[seen.is]();
  return (
    <section className="over" aria-label={c.bar}>
      <div className="over__head">
        <button type="button" className="over__open" aria-label={c.settings(name)} onClick={() => go({ panel: 'satellite' })}>
          <Satellite size={18} aria-hidden />
          <span>{name}</span>
          <ChevronRight size={16} aria-hidden />
        </button>
        <IconButton label={c.off} icon={EyeOff} onClick={() => showOnly(on, null)} />
      </div>
      {text && (
        <p className="small" role="status">
          {text}
        </p>
      )}
    </section>
  );
}
