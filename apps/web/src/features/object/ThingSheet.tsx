import { Button, IconButton, Note, Skeleton, State } from '@jafari/maps-ui';
import { CameraOff, Copy, MapPinOff, RefreshCw, Route, Share2 } from 'lucide-react';
import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { spaceDict } from '../../i18n/space';
import { unitName } from '../../i18n/units';
import { ApiError, nearestSettlement } from '../../lib/api';
import { getSnapshot, getThing, nameOf, type ThingCard, type ThingProp, webLink } from '../../lib/catalog';
import { can, useDataset, useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { exact, isDay, relative } from '../../lib/freshness';
import { formatCoords } from '../../lib/geo';
import type { Thing } from '../../lib/nav';
import { thingTitle } from '../../lib/thingName';
import { copy, share } from '../../lib/share';
import { layerIcon } from '../../lib/icons';
import { type PinSpec, reveal, useMap, usePins } from '../../map/controller';
import { SourceLine, StatusTag, useNow } from '../layers/Fresh';
import { followCatalog, useCatalog } from '../layers/store';
import { routeWith } from '../route/store';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { Beside, inWords, Launch } from './Launch';
import { SaveButton } from './ObjectSheet';

/** The card of an object of a data source: an earthquake, a weather station, a camera. */
export default function ThingSheet({ thing, onClose }: { thing: Thing; onClose(): void }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  const map = useMap();
  const f = useFormat();
  const id = `${thing.source}/${thing.id}`;
  useEffect(followCatalog, []);
  const layer = useCatalog((s) => s.catalog?.layers.find((l) => l.source?.id === thing.source && l.origin === 'source'));
  // A new version of the source may have a new observation of the same object.
  // So may another source that tells of the same event.
  const versions = useCatalog((s) => (layer?.sameEvent ? s.catalog?.layers.filter((l) => l.sameEvent === layer.sameEvent).map((l) => l.version).join() : layer?.version) ?? '');
  const { data, error, reload } = useLoad(`${id} ${lang} ${versions}`, (s) => getThing(thing, lang, s), { keep: true });
  const card = data && data.id === thing.id ? data : null;

  const shown = useRef<string | null>(null);
  useEffect(() => {
    if (!card || !map || shown.current === id) return;
    shown.current = id;
    reveal(card.position, { bbox: card.bbox, zoom: 9 });
  }, [card, map, id]);

  const kind = card?.category ? nameOf(card.category.names, lang, '') : '';
  const theme = layer ? nameOf(layer.names, lang, '') : '';
  const own = card && thingTitle(card, layer, lang, t, (v) => f.number(v, 1));
  const name = own?.title || kind || theme || thing.id;
  const under = [theme !== name && theme, kind !== name && kind].filter(Boolean).join(', ');
  usePins(useMemo((): PinSpec[] => (card ? [{ key: id, position: card.position, label: name, kind: 'pin', icon: layer ? layerIcon(layer.icon) : undefined }] : []), [card, id, name, layer]));

  // What was read stays readable when the next request fails.
  if (error && !card) {
    const gone = error instanceof ApiError && error.status === 404;
    return (
      <Sheet id={id} title={(gone ? theme : '') || (gone ? c.thing.gone : t.errors.server)} onClose={onClose}>
        {gone ? <State icon={MapPinOff} title={c.thing.gone} text={c.thing.goneText} /> : <Failure error={error} retry={reload} />}
      </Sheet>
    );
  }
  if (!card)
    return (
      <Sheet id={id} title={t.app.loading} heading={<Skeleton width="60%" />} onClose={onClose}>
        <div className="pad stack" role="status" aria-label={t.app.loading}>
          <Skeleton height={44} />
          <Skeleton width="80%" />
          <Skeleton width="55%" />
        </div>
      </Sheet>
    );
  return (
    <Sheet id={id} title={name} heading={under && <p className="muted">{under}</p>} onClose={onClose} actions={<IconButton label={t.object.share} icon={Share2} onClick={() => void share(name)} />}>
      <div className="pad actions">
        <Button variant="primary" icon={Route} onClick={() => routeWith('to', card.position, name)}>
          {c.thing.route}
        </Button>
        <SaveButton position={card.position} name={name} />
      </div>
      {card.planned && <Launch key={card.id} card={card} planned={card.planned} />}
      <Beside key={`${id}/beside`} card={card} layer={layer} />
      {card.snapshot && <Snapshot thing={thing} name={name} />}
      <Facts card={card} original={own?.original} near={!!own?.original || !nameOf(card.names, lang, '')} />
      {card.source && (
        <div className="pad stack stack--tight">
          <SourceLine source={card.source} />
        </div>
      )}
      {card.status !== 'current' && (
        <div className="pad">
          <Note tone={card.status === 'local' ? 'info' : 'warning'}>{c.statusText[card.status]}</Note>
        </div>
      )}
      {card.also.map((o) => (
        <Also key={`${o.layer}/${o.id}`} card={o} />
      ))}
    </Sheet>
  );
}

const Row = ({ label, children }: { label: string; children: ReactNode }) => (
  <div className="fact">
    <dt>{label}</dt>
    <dd>{children}</dd>
  </div>
);

/** Our own measurement, and it says so. Without an answer there is no line: nothing is guessed. */
function Near({ card }: { card: ThingCard }) {
  const c = useT().catalog.near;
  const lang = useLang();
  const f = useFormat();
  const d = useDataset();
  const { data } = useLoad(d && can(d, 'search') ? `${d.id} ${d.version} ${lang} ${card.position}` : null, (s) => nearestSettlement(card.position, lang, d!.id, s));
  if (!d || !data || data.distance === null) return null;
  return (
    <Row label={c.label}>
      {c.of(data.name, f.distance(data.distance))}
      <span className="cap muted small">{c.hint(d.names?.[lang] ?? d.id)}</span>
    </Row>
  );
}

/** What another source says of the same event: apart, with its own name and licence. */
function Also({ card }: { card: ThingCard }) {
  const t = useT();
  const lang = useLang();
  const id = useId();
  const source = card.source ? nameOf(card.source.names, lang, card.source.name) : card.layer;
  return (
    <section className="section" aria-labelledby={id}>
      <h3 id={id}>{t.catalog.thing.also(source)}</h3>
      <p className="muted small">{[nameOf(card.names, lang, ''), t.catalog.thing.alsoText].filter(Boolean).join('. ')}</p>
      <Facts card={card} flush />
      {card.source && <SourceLine source={card.source} />}
    </section>
  );
}

function Facts({ card, original = '', near = false, flush = false }: { card: ThingCard; original?: string; near?: boolean; flush?: boolean }) {
  const t = useT();
  const c = t.catalog;
  const lang = useLang();
  useNow();
  const coords = formatCoords(card.position);
  const kind = card.time?.kind ?? 'observation';
  const observed = card.observed ?? card.time?.observed ?? null;
  const fetched = card.time?.fetched ?? null;
  return (
    <dl className={flush ? 'facts facts--flush' : 'facts'}>
      {original && (
        <Row label={c.original}>
          {/* The words of the source are in its own language. */}
          <span lang={card.names[lang] ? lang : card.names.en ? 'en' : undefined}>{original}</span>
        </Row>
      )}
      {near && <Near card={card} />}
      {observed !== null && (
        <Row label={card.planned ? spaceDict[lang].updated : { observation: c.thing.observed, forecast: c.thing.forecast, reference: c.thing.reference }[kind]}>
          {exact(observed, lang)}
          {/* Long ago it is the date once more. */}
          {kind !== 'reference' && !isDay(observed) && !exact(observed, lang).startsWith(relative(observed, t, lang)) && <span className="cap muted small">{relative(observed, t, lang)}</span>}
        </Row>
      )}
      {card.until !== null && <Row label={c.thing.until}>{exact(card.until, lang)}</Row>}
      {(card.planned ? inWords(card.props, spaceDict[lang]) : card.props).map((p) => (
        <Row key={p.id} label={nameOf(p.names, lang, p.id)}>
          <Value prop={p} />
        </Row>
      ))}
      {card.page && (
        <Row label={c.camera.page}>
          <a className="link" href={card.page} target="_blank" rel="noopener noreferrer nofollow">
            {new URL(card.page).hostname.replace(/^www\./, '')}
          </a>
        </Row>
      )}
      <div className="fact">
        <dt>{t.object.coords}</dt>
        <dd className="fact__copy">
          <span className="jm-num">{coords}</span>
          <IconButton label={t.object.copyCoords} icon={Copy} size={18} onClick={() => void copy(coords)} />
        </dd>
      </div>
      <Row label={c.thing.fetched}>
        {fetched !== null && relative(fetched, t, lang)}
        <span className="cap small">
          <StatusTag status={card.status} />
        </span>
      </Row>
    </dl>
  );
}

function Value({ prop: { value, unit, texts } }: { prop: ThingProp }) {
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  if (typeof value === 'boolean') return value ? t.catalog.thing.yes : t.catalog.thing.no;
  const said = nameOf(texts, lang, '');
  if (said) return said;
  const link = webLink(value);
  if (link)
    return (
      <a className="link" href={link} target="_blank" rel="noopener noreferrer nofollow">
        {new URL(link).hostname.replace(/^www\./, '')}
      </a>
    );
  const shown = typeof value === 'number' ? f.number(value, Math.abs(value) < 10 ? 2 : 1).replace(/^-/, '\u2212') : value;
  // A degree of an angle stands at the number, a unit after a space.
  return <span className="jm-num">{unit ? `${shown}${unit === '°' ? '' : '\u00A0'}${unitName(unit, lang)}` : shown}</span>;
}

function Snapshot({ thing, name }: { thing: Thing; name: string }) {
  const t = useT();
  const c = t.catalog.camera;
  const lang = useLang();
  useNow();
  const [round, setRound] = useState(0);
  const { data, error, loading } = useLoad(`${thing.source}/${thing.id} ${round}`, (s) => getSnapshot(thing, s), { keep: true });
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    if (!data) return setSrc(null);
    const url = URL.createObjectURL(data.blob);
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [data]);
  return (
    <figure className="pad stack stack--tight snapshot" aria-busy={loading}>
      {error ? <State icon={CameraOff} title={c.none} text={c.noneText} /> : src ? <img src={src} alt={c.alt(name)} /> : <Skeleton height={190} />}
      <figcaption>
        <span className="muted small">{!error && data?.received ? c.taken(`${exact(data.received, lang)} (${relative(data.received, t, lang)})`) : ''}</span>
        <IconButton label={c.refresh} icon={RefreshCw} size={18} disabled={loading} onClick={() => setRound((r) => r + 1)} />
      </figcaption>
    </figure>
  );
}
