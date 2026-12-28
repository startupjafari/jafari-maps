import { Button, Skeleton, State } from '@jafari/maps-ui';
import { Banknote, Coffee, Crosshair, Earth, Fuel, History, Hospital, Hotel, Hourglass, Landmark, type LucideIcon, MapPin, Moon, Orbit, Pill, SearchX, ShoppingCart, SquareParking, Utensils, WifiOff } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { className } from '../../i18n/classes';
import { type Hit, isPartial } from '../../lib/api';
import { can } from '../../lib/data';
import { bodiesDict } from '../../i18n/bodies';
import { usePlace } from '../../lib/place';
import { kindIcon } from '../planet/kinds';
import { openElsewhere, useElsewhere, useWorldDataset } from './worlds';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { boundsOf, formatCoords } from '../../lib/geo';
import { classIcon } from '../../lib/icons';
import { back, useNav } from '../../lib/nav';
import { usePhone } from '../../lib/media';
import { type PinSpec, usePins, useMap, viewBounds, inView, framing } from '../../map/controller';
import { Sheet } from '../Sheet';
import { type Option, openHit, submitQuery, useOptions } from './options';
import { forget, remember, searchUi, useSearchUi } from './store';
import { usePlaceSearch } from './usePlaceSearch';

/** The words GeoSearch knows as category names (geosearch::lexicon). */
const CATEGORIES: readonly { key: keyof ReturnType<typeof useT>['categories']; icon: LucideIcon; q: { kk: string; ru: string; en: string } }[] = [
  { key: 'food', icon: Utensils, q: { kk: 'Мейрамхана', ru: 'Ресторан', en: 'Restaurant' } },
  { key: 'cafe', icon: Coffee, q: { kk: 'Кафе', ru: 'Кафе', en: 'Cafe' } },
  { key: 'shop', icon: ShoppingCart, q: { kk: 'Супермаркет', ru: 'Супермаркет', en: 'Supermarket' } },
  { key: 'pharmacy', icon: Pill, q: { kk: 'Дәріхана', ru: 'Аптека', en: 'Pharmacy' } },
  { key: 'atm', icon: Banknote, q: { kk: 'Банкомат', ru: 'Банкомат', en: 'ATM' } },
  { key: 'fuel', icon: Fuel, q: { kk: 'Жанармай бекеті', ru: 'АЗС', en: 'Gas station' } },
  { key: 'hotel', icon: Hotel, q: { kk: 'Қонақүй', ru: 'Гостиница', en: 'Hotel' } },
  { key: 'hospital', icon: Hospital, q: { kk: 'Аурухана', ru: 'Больница', en: 'Hospital' } },
  { key: 'parking', icon: SquareParking, q: { kk: 'Автотұрақ', ru: 'Парковка', en: 'Parking' } },
  { key: 'attraction', icon: Landmark, q: { kk: 'Көрікті жер', ru: 'Достопримечательность', en: 'Attraction' } },
];

/** The search the map has already moved for: opening the panel again must not move it. */
let framed = '';

/** `children`: what stands under the empty field instead of the categories of the Earth. */
export function SearchSheet({ onClose, none, children }: { onClose(): void; none?: { title: string; text: string }; children?: ReactNode }) {
  const t = useT();
  const typing = useSearchUi((s) => s.typing);
  const q = useNav((n) => n.q);
  const dataset = useWorldDataset();
  const phone = usePhone();
  const body = useNav((n) => n.body);
  const results = !typing && !!q && !body;
  if (!body && dataset && !can(dataset, 'search'))
    return (
      <Sheet id="search-off" title={t.search.title} onClose={onClose} focus={false}>
        <State icon={SearchX} title={t.search.unavailable} text={t.search.unavailableText} />
      </Sheet>
    );
  return results ? (
    <Results q={q} onClose={onClose} />
  ) : (
    <Sheet id="search" title={t.search.title} onClose={onClose} focus={false} reversed snap={phone ? 'full' : 'half'}>
      <Suggestions none={none}>{children}</Suggestions>
    </Sheet>
  );
}

function Suggestions({ none, children }: { none?: { title: string; text: string }; children?: ReactNode }) {
  const t = useT();
  const lang = useLang();
  const { options, loading, error, reload } = useOptions();
  const { text, active } = useSearchUi((s) => s);
  const phone = usePhone();
  const empty = text.trim().length < 2;
  useEffect(() => {
    if (active >= 0) document.getElementById(`option-${active}`)?.scrollIntoView({ block: 'nearest' });
  }, [active]);

  if (error) return <Failure error={error} retry={reload} />;
  const recent = empty && options.length > 0 && (
    <div className="section section--head">
      <h3>{t.search.recent}</h3>
      <Button variant="ghost" onClick={forget}>
        {t.search.clearRecent}
      </Button>
      <p className="muted">{t.search.recentNote}</p>
    </div>
  );
  return (
    <>
      {!phone && recent}
      {/* On a phone the order is reversed: the first item is at the bottom, next to the field. */}
      <ul id="search-options" role="listbox" aria-label={t.search.results} className={phone ? 'list list--up' : 'list'} onPointerDown={(e) => e.preventDefault()}>
        {options.map((o, i) => (
          <li
            key={o.key}
            id={`option-${i}`}
            role="option"
            aria-selected={i === active}
            className="row"
            data-active={i === active || undefined}
            onPointerMove={() => i !== active && searchUi.set({ active: i })}
            onClick={() => {
              o.run();
              if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
            }}
          >
            <OptionBody option={o} />
          </li>
        ))}
      </ul>
      {!options.length && loading && <ListSkeleton rows={4} />}
      {/* Always here: a screen reader tells what appears in it while the focus stays in the field. */}
      <div role="status">{!options.length && !loading && !empty && <State icon={SearchX} title={none?.title ?? t.search.none} text={none?.text ?? t.search.noneText} />}</div>
      {phone && recent}
      {empty && children}
      {empty && !children && (
        <div className="section">
          <h3>{t.search.categories}</h3>
          <div className="cats">
            {CATEGORIES.map(({ key, icon: Icon, q }) => (
              <button
                key={key}
                type="button"
                className="cat"
                onClick={() => {
                  submitQuery(q[lang]);
                  searchUi.set({ area: viewBounds() });
                }}
              >
                <Icon size={18} aria-hidden />
                {t.categories[key]}
              </button>
            ))}
          </div>
        </div>
      )}
    </>
  );
}

function OptionBody({ option: o }: { option: Option }) {
  const t = useT();
  const c = bodiesDict[useLang()];
  const place = usePlace();
  const body = useNav((n) => n.body);
  if (o.kind === 'world') return <RowBody icon={worldIcon(o.body)} title={c.names[o.body ?? 'earth'] ?? o.body ?? ''} text={c.go[o.body ?? 'earth']} />;
  if (o.kind === 'elsewhere') return <ElsewhereBody body={o.body} hit={o.hit} />;
  if (o.kind === 'recent') return <RowBody icon={History} title={o.text} />;
  if (o.kind === 'coords') return <RowBody icon={Crosshair} title={body ? place(o.position) : formatCoords(o.position)} text={t.search.coords} />;
  if (o.kind === 'hit' && body) return <OnBody hit={o.hit} />;
  return <HitBody hit={o.hit} />;
}

const worldIcon = (body: string | null): LucideIcon => (body === null ? Earth : body === 'moon' ? Moon : Orbit);

/** Of the body on the map: there are no addresses, so it says where the thing is. */
function OnBody({ hit }: { hit: Hit }) {
  const lang = useLang();
  const place = usePlace();
  const kind = className(hit.class, lang);
  return <RowBody icon={kindIcon(hit.class)} title={hit.name || kind} text={`${kind}, ${place(hit.position, 1)}`} />;
}

/** Of another world than the one on the map: first of all, of which one. */
function ElsewhereBody({ body, hit }: { body: string | null; hit: Hit }) {
  const lang = useLang();
  const kind = className(hit.class, lang);
  return <RowBody icon={worldIcon(body)} title={hit.name || kind} text={[bodiesDict[lang].names[body ?? 'earth'] ?? body, kind, !body && hit.address !== hit.name && hit.address].filter(Boolean).join(', ')} />;
}

export function HitBody({ hit }: { hit: Hit }) {
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  const kind = className(hit.class, lang);
  if (hit.class === 'coordinate')
    return (
      <RowBody
        icon={classIcon(hit.class)}
        title={formatCoords(hit.position)}
        text={[kind, hit.address && t.search.near(hit.address)].filter(Boolean).join(', ')}
        side={hit.distance !== null ? f.distance(hit.distance) : undefined}
      />
    );
  const detail = [kind.toLowerCase() !== hit.name.toLowerCase() && kind, hit.address !== hit.name && hit.address].filter(Boolean).join(', ');
  return <RowBody icon={classIcon(hit.class)} title={hit.name || kind} text={detail} side={hit.distance !== null ? f.distance(hit.distance) : undefined} />;
}

export function RowBody({ icon: Icon = MapPin, title, text, side }: { icon?: LucideIcon; title: string; text?: string; side?: string }) {
  return (
    <>
      <Icon size={20} aria-hidden />
      <span className="row__text">
        <span className="row__title">{title}</span>
        {text && <span className="row__sub">{text}</span>}
      </span>
      {side && <span className="row__side jm-num">{side}</span>}
    </>
  );
}

export function ListSkeleton({ rows }: { rows: number }) {
  const t = useT();
  return (
    <div role="status" aria-label={t.app.loading}>
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="row">
          <Skeleton width={20} height={20} />
          <span className="row__text">
            <Skeleton width={`${70 - ((i * 13) % 30)}%`} />
            <Skeleton width={`${45 + ((i * 17) % 30)}%`} height={10} />
          </span>
        </div>
      ))}
    </div>
  );
}

/** `waiting`: the request is repeated without a press, which is no error yet. */
export function Failure({ error, retry, waiting }: { error: unknown; retry?(): void; waiting?: boolean }) {
  const t = useT();
  const { title, text } = explain(error);
  const action = retry && <Button onClick={retry}>{t.app.retry}</Button>;
  if (waiting)
    return (
      <div role="status">
        <State icon={Hourglass} title={title} text={t.errors.preparingAgain} action={action} />
      </div>
    );
  return <State icon={WifiOff} tone="error" title={title} text={text} action={action} />;
}

/** The most the server returns; the dictionaries name it as well. */
const LIMIT = 200;

function Results({ q, onClose }: { q: string; onClose(): void }) {
  const t = useT();
  const map = useMap();
  const area = useSearchUi((s) => s.area);
  const [hover, setHover] = useState<string | null>(null);
  const [moved, setMoved] = useState(false);
  const { data: hits, error, loading, reload } = usePlaceSearch(q, { limit: LIMIT, bbox: area });
  const { hits: elsewhere } = useElsewhere(area ? '' : q);

  useEffect(() => setMoved(false), [q, area]);
  useEffect(() => {
    if (hits?.length) remember(q);
    // A search without an area may find everything elsewhere: show the best of it.
    if (!hits?.length || !map || area || framed === q) return;
    framed = q;
    if (!hits.slice(0, 5).some((h) => inView(h.position))) {
      const near = hits[0]!.position;
      const close = hits.filter((h) => Math.abs(h.position[0] - near[0]) < 0.3 && Math.abs(h.position[1] - near[1]) < 0.2);
      const b = boundsOf(close.map((h) => h.position));
      if (b) map.fitBounds(b, { padding: framing(56), maxZoom: 16 });
    }
  }, [hits, map, area, q]);
  useEffect(() => {
    if (!map) return;
    let first = true;
    // The first moveend may be our own fitBounds above.
    const settle = setTimeout(() => (first = false), 1500);
    const off = map.on('moveend', () => !first && setMoved(true));
    return () => {
      clearTimeout(settle);
      off();
    };
  }, [map, q, area]);

  usePins(
    useMemo(
      (): PinSpec[] =>
        (hits ?? []).map((h) => ({
          key: h.id,
          position: h.position,
          label: h.name,
          kind: 'dot',
          active: h.id === hover,
          onClick: () => openHit(h, q),
        })),
      [hits, hover, q],
    ),
  );

  // A long list: it is not drawn anew when the pointer goes over it.
  const rows = useMemo(
    () => (
      <ul className="list">
        {hits?.map((h) => (
          <li key={h.id}>
            <button
              type="button"
              className="row"
              onClick={() => openHit(h, q)}
              onPointerEnter={(e) => e.pointerType === 'mouse' && setHover(h.id)}
              onPointerLeave={() => setHover(null)}
              onFocus={() => setHover(h.id)}
              onBlur={() => setHover(null)}
            >
              <HitBody hit={h} />
            </button>
          </li>
        ))}
      </ul>
    ),
    [hits, q],
  );

  return (
    <Sheet
      id={`results-${q}`}
      title={q}
      heading={
        hits && (
          <>
            {hits.length > 0 && <p className="muted">{hits.length < LIMIT ? t.search.found(hits.length) : t.search.capped}</p>}
            {isPartial(hits) && <p className="muted">{t.world.partial}</p>}
          </>
        )
      }
      onBack={() => back({ q: '', panel: 'search' })}
      onClose={onClose}
      focus
    >
      {moved && (
        <div className="pad">
          <Button block onClick={() => searchUi.set({ area: viewBounds() })}>
            {t.search.here}
          </Button>
        </div>
      )}
      {error ? (
        <Failure error={error} retry={reload} />
      ) : loading || !hits ? (
        <ListSkeleton rows={6} />
      ) : !hits.length && !elsewhere.length ? (
        <State
          icon={SearchX}
          title={area ? t.search.noneHere : t.search.none}
          text={area ? t.search.noneHereText : t.search.noneText}
          action={area && <Button onClick={() => searchUi.set({ area: null })}>{t.search.everywhere}</Button>}
        />
      ) : (
        <>
          {rows}
          {elsewhere.length > 0 && (
            <ul className="list">
              {elsewhere.map((x) => (
                <li key={`${x.body} ${x.hit.id}`}>
                  <button type="button" className="row" onClick={() => openElsewhere(x)}>
                    <ElsewhereBody {...x} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </Sheet>
  );
}
