import { IconButton } from '@jafari/maps-ui';
import { ChevronRight, Columns2, EyeOff, Satellite, X } from 'lucide-react';
import { useLang } from '../../i18n';
import { pictureDate, satelliteDict } from '../../i18n/satellite';
import { type CatalogLayer, nameOf } from '../../lib/catalog';
import { go, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore } from '../../map/controller';
import { showOnly } from '../layers/store';
import { type Pair, seenAt, seenFrom } from './days';
import { useHalves } from './halves';
import './compare.css';
import { endCompare, useCentre, useDay, useDays, usePair, usePictures } from './store';

/** Of what day the picture is, whatever sheet is open: it is not a view of today. */
export function PictureBar() {
  const on = usePictures();
  const open = useNav((n) => n.panel === 'satellite');
  const pair = usePair();
  const top = on.at(-1);
  if (pair && !open) return <PairBar pair={pair} />;
  return top && !open ? <Bar key={top.id} layer={top} on={on} /> : null;
}

function PairBar({ pair }: { pair: Pair }) {
  const lang = useLang();
  const c = satelliteDict[lang].compare;
  const at = useCentre();
  const zoom = useStore(cameraStore, (x) => Math.floor(x.zoom * 4) / 4);
  const [left, right] = useHalves(pair, at, zoom, lang);
  return (
    <section className="over" aria-label={c.title}>
      <div className="over__head">
        <button type="button" className="over__open" onClick={() => go({ panel: 'satellite' })}>
          <Columns2 size={18} aria-hidden />
          <span>{c.title}</span>
          <ChevronRight size={16} aria-hidden />
        </button>
        <IconButton label={c.end} icon={X} onClick={() => endCompare(pair)} />
      </div>
      <p className="small compare__days" role="status">
        <span>
          {c.left}: <strong>{left.text}</strong>
        </span>
        <span>
          {c.right}: <strong>{right.text}</strong>
        </span>
      </p>
    </section>
  );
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
