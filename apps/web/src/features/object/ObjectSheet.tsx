import type { LngLat } from '@jafari/maps';
import { Button, IconButton, Note, Skeleton, State, toast } from '@jafari/maps-ui';
import { Bookmark, BookmarkCheck, ChevronDown, Copy, MapPinOff, Route, Share2, FileText } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { t as dict, useLang, useT } from '../../i18n';
import { buildingsDict } from '../../i18n/buildings';
import { className } from '../../i18n/classes';
import { ApiError, type FeatureCard, getFeature, reverse } from '../../lib/api';
import { can, datasetDate, useDataset, useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { formatCoords } from '../../lib/geo';
import { clock, parseHours, today } from '../../lib/hours';
import { back, useNav } from '../../lib/nav';
import { copy, share } from '../../lib/share';
import { sourceName, sourceUrl } from '../../lib/sources';
import { isWorld, ownerOf, useWorld } from '../../lib/world';
import { offsetsAt, openAt } from '../../lib/zones';
import { nanoDict } from '../../i18n/nano';
import { reportOf } from '../nano/start';
import { classIcon } from '../../lib/icons';
import { cameraStore, type PinSpec, reveal, useMap, usePins } from '../../map/controller';
import { bottomOf, heightOf, isBuilding, useOf } from '../buildings/facts';
import { addPlace, placeAt, removePlace, usePlaces } from '../places/store';
import { routeWith } from '../route/store';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ElevationFact } from './ElevationFact';
import { whereSeen } from './seen';

export function ObjectSheet({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const dataset = useDataset();
  const map = useMap();
  const seenId = useRef('');
  const q = useNav((n) => n.q);
  // The id alone does not tell the country; the object was seen here or found by the search.
  const seen = useRef<LngLat>(cameraStore.get().center);
  if (seenId.current !== id) [seenId.current, seen.current] = [id, whereSeen(id) ?? cameraStore.get().center];
  const { data, error, waiting, reload } = useLoad(dataset && `${dataset.id} ${dataset.version} ${id} ${lang}`, (s) => getFeature(dataset!.id, id, lang, isWorld(dataset) ? seen.current : undefined, s));

  // Opened from a link: the camera may be elsewhere or absent.
  const shown = useRef<string | null>(null);
  useEffect(() => {
    if (!data || !map || shown.current === id) return;
    shown.current = id;
    reveal(data.position, { bbox: data.bbox });
  }, [data, map, id]);

  // A building stands out whole while its card is open.
  useEffect(() => {
    if (!map || !data) return;
    map.setSelected([data.id]);
    return () => map.setSelected([]);
  }, [map, data]);

  const kind = data ? className(data.class, lang) : '';
  const name = data?.name || kind;
  usePins(useMemo((): PinSpec[] => (data ? [{ key: data.id, position: data.position, label: name, kind: 'pin', icon: classIcon(data.class) }] : []), [data, name]));

  const onBack = q ? () => back({ panel: 'search', object: null }) : undefined;
  const gone = error instanceof ApiError && error.status === 404;
  if (error)
    return (
      <Sheet id={id} title={gone ? t.object.missing : explain(error).title} onClose={onClose} onBack={onBack}>
        {gone ? (
          <State icon={MapPinOff} title={t.object.gone} text={t.object.goneText} />
        ) : (
          <Failure error={error} retry={reload} waiting={waiting} />
        )}
      </Sheet>
    );
  if (!data)
    return (
      <Sheet id={id} title={t.app.loading} heading={<Skeleton width="60%" />} onClose={onClose} onBack={onBack}>
        <div className="pad stack" role="status" aria-label={t.app.loading}>
          <Skeleton height={44} />
          <Skeleton width="80%" />
          <Skeleton width="55%" />
          <Skeleton width="70%" />
        </div>
      </Sheet>
    );
  return (
    <Sheet
      id={id}
      title={name}
      heading={name !== kind && <p className="muted">{kind}</p>}
      onClose={onClose}
      onBack={onBack}
      actions={<IconButton label={t.object.share} icon={Share2} onClick={() => void share(name)} />}
    >
      <PointActions position={data.position} name={name} kind={data.class} />
      <Facts data={data} />
    </Sheet>
  );
}

function PointActions({ position, name, kind }: { position: LngLat; name: string; kind: string }) {
  const t = useT();
  const lang = useLang();
  return (
    <div className="pad actions">
      <Button variant="primary" icon={Route} onClick={() => routeWith('to', position, name)}>
        {t.object.route}
      </Button>
      <SaveButton position={position} name={name} />
      <Button icon={FileText} onClick={() => void reportOf({ name, at: position, class: kind, bounds: null, land: null })}>
        {nanoDict[lang].report}
      </Button>
    </div>
  );
}

export function SaveButton({ position, name }: { position: LngLat; name: string }) {
  const t = useT();
  const items = usePlaces((s) => s.items);
  const [busy, setBusy] = useState(false);
  const saved = placeAt(items, position);
  return (
    <Button
      icon={saved ? BookmarkCheck : Bookmark}
      aria-pressed={!!saved}
      loading={busy}
      disabled={!items}
      onClick={async () => {
        setBusy(true);
        try {
          if (saved) await removePlace(saved);
          else {
            await addPlace({ name: name.slice(0, 200), note: '', position, color: 'blue' });
            toast(dict().places.added);
          }
        } catch (e) {
          toast(explain(e).title, { tone: 'error' });
        } finally {
          setBusy(false);
        }
      }}
    >
      {saved ? t.object.saved : t.object.save}
    </Button>
  );
}

/** `from`: the value was added to the object from another source. */
function Fact({ label, children, copyText, copyLabel, from }: { label: string; children: ReactNode; copyText?: string; copyLabel?: string; from?: string }) {
  const t = useT();
  const note = from && <span className="cap muted small">{t.object.fromSource(sourceName(from))}</span>;
  return (
    <div className="fact">
      <dt>{label}</dt>
      {copyText ? (
        <dd className="fact__copy">
          <span>
            {children}
            {note}
          </span>
          <IconButton label={copyLabel ?? label} icon={Copy} size={18} onClick={() => void copy(copyText)} />
        </dd>
      ) : (
        <dd>
          {children}
          {note}
        </dd>
      )}
    </div>
  );
}

/** Only http(s) links, only what parses: the value comes from a public database. */
export function safeUrl(raw: string): URL | null {
  try {
    const u = new URL(/^[a-z][a-z0-9+.-]*:/i.test(raw) ? raw : `https://${raw}`);
    return (u.protocol === 'https:' || u.protocol === 'http:') && u.hostname.includes('.') ? u : null;
  } catch {
    return null;
  }
}
const split = (s: string | undefined) => (s ? s.split(';').map((x) => x.trim()).filter(Boolean) : []);
const measureOf = (s: string | undefined) => {
  const m = /^(-?\d+(?:\.\d+)?)\s*m?$/.exec(s ?? '');
  return m ? Number(m[1]) : null;
};

function Facts({ data }: { data: FeatureCard }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const a = data.attrs;
  const o = t.object;
  const phones = [...new Set([...split(a.phone), ...split(a['contact:phone']), ...split(a['contact:mobile'])])];
  const site = [a.website, a['contact:website']].map((s) => s && safeUrl(split(s)[0] ?? '')).find(Boolean);
  const email = [a.email, a['contact:email']].find((s) => s && /^[^\s@:/?]+@[^\s@:/?]+$/.test(s));
  const population = Number(a.population);
  const ele = measureOf(a.ele);
  const others = [...new Set(['local', 'kk', 'ru', 'en'].filter((l) => l !== lang).map((l) => data.names[l]))].filter((n) => n && n !== data.name);
  const coords = formatCoords(data.position);
  // The card knows only the address tags of the object itself, in the local language.
  // The search index also takes them from the building around it, and translates.
  const dataset = useDataset();
  const asOf = datasetDate(ownerOf(dataset, data.dataset)?.version);
  const near = useLoad(can(dataset, 'search') ? `${dataset!.id} ${data.id} ${lang}` : null, (s) => reverse(data.position, lang, dataset!.id, 20, s));
  /** The source of an added field: `source:phone=overture`. */
  const from = (...keys: string[]) => keys.map((k) => a[k] && a[`source:${k}`]).find(Boolean) || undefined;
  const hit = near.data?.find((h) => h.id === data.id);
  const address = hit ? [hit.name !== data.name && /\d/.test(hit.name) && hit.name, hit.address].filter(Boolean).join(', ') || data.address : data.address;
  return (
    <>
      <dl className="facts">
        {near.loading ? (
          <Fact label={o.address}>
            <Skeleton width="80%" />
          </Fact>
        ) : (
          address && (
            <Fact label={o.address} copyText={address} copyLabel={o.copyAddress}>
              {address}
            </Fact>
          )
        )}
        {a.opening_hours && <Hours raw={a.opening_hours} from={from('opening_hours')} of={data.dataset} at={data.position} />}
        {phones.length > 0 && (
          <Fact label={o.phone} from={from('phone', 'contact:phone', 'contact:mobile')}>
            {phones.map((p) => (
              <a key={p} className="link jm-num" href={`tel:${p.replace(/[^\d+]/g, '')}`}>
                {p}
              </a>
            ))}
          </Fact>
        )}
        {site && (
          <Fact label={o.website} from={from('website', 'contact:website')}>
            <a className="link" href={site.href} target="_blank" rel="noopener noreferrer nofollow">
              {site.hostname.replace(/^www\./, '')}
            </a>
          </Fact>
        )}
        {email && (
          <Fact label={o.email} from={from('email', 'contact:email')}>
            <a className="link" href={`mailto:${email}`}>
              {email}
            </a>
          </Fact>
        )}
        {population > 0 && <Fact label={o.population} from={from('population')}>{o.people(population)}</Fact>}
        {/* A surveyed height beats the model, and two numbers would only raise questions. */}
        {ele !== null ? <Fact label={o.elevation} from={from('ele')}>{`${f.number(ele)}\u00A0${t.units.m}`}</Fact> : <ElevationFact point={data.position} />}
        <BuildingFacts data={data} from={from} />
        {a['building:levels'] && <Fact label={o.levels} from={from('building:levels')}>{a['building:levels']}</Fact>}
        {a.cuisine && <Fact label={o.cuisine}>{split(a.cuisine).join(', ').replace(/_/g, ' ')}</Fact>}
        {a.brand && a.brand !== data.name && <Fact label={o.brand} from={from('brand')}>{a.brand}</Fact>}
        {a.operator && a.operator !== data.name && <Fact label={o.operator} from={from('operator')}>{a.operator}</Fact>}
        {a.ref && <Fact label={o.ref}>{a.ref}</Fact>}
        {others.length > 0 && <Fact label={o.otherNames}>{others.join(', ')}</Fact>}
        <Fact label={o.coords} copyText={coords} copyLabel={o.copyCoords}>
          <span className="jm-num">{coords}</span>
        </Fact>
        {a.source && <Source attrs={a} />}
        {asOf !== null && <Fact label={t.catalog.thing.mapData}>{t.catalog.thing.mapAsOf(f.date(asOf))}</Fact>}
      </dl>
      {!a.source && (
        <div className="pad">
          <Note>{o.unverified}</Note>
        </div>
      )}
    </>
  );
}

/** What is known of a building; the height is always said, or that it is not known. */
function BuildingFacts({ data, from }: { data: FeatureCard; from(key: string): string | undefined }) {
  const t = useT();
  const f = useFormat();
  const b = buildingsDict[useLang()];
  const a = data.attrs;
  const height = heightOf(a);
  const bottom = bottomOf(a);
  const use = useOf(a.kind, b.uses);
  const metres = (v: number) => `${f.number(v, 1)}\u00A0${t.units.m}`;
  if (height.from === 'unknown' && !isBuilding(data)) return null;
  return (
    <>
      {use && <Fact label={b.use}>{use}</Fact>}
      {height.from === 'unknown' ? (
        <Fact label={t.object.height}>
          {b.unknown}
          <span className="cap muted small">{b.drawn}</span>
        </Fact>
      ) : (
        <Fact label={t.object.height} from={from(height.from === 'given' ? 'height' : 'building:levels')}>
          {height.from === 'levels' && '≈\u00A0'}
          {metres(height.metres)}
          <span className="cap muted small">{height.from === 'given' ? b.given : b.counted}</span>
        </Fact>
      )}
      {bottom !== null && <Fact label={b.bottom}>{metres(bottom)}</Fact>}
    </>
  );
}

function Source({ attrs: a }: { attrs: Record<string, string> }) {
  const t = useT();
  const f = useFormat();
  const url = sourceUrl(useDataset(), a.source!);
  const confidence = Number(a['source:confidence']);
  return (
    <Fact label={t.object.source}>
      {url ? (
        <a className="link" href={url} target="_blank" rel="noopener noreferrer">
          {sourceName(a.source!)}
        </a>
      ) : (
        sourceName(a.source!)
      )}
      {confidence > 0 && confidence <= 1 && <span className="cap muted small">{t.object.confidence(`${f.number(Math.round(confidence * 100))}\u00A0%`)}</span>}
      {a['source:id'] && (
        <span className="cap muted small">
          {t.object.sourceId}: {a['source:id']}
        </span>
      )}
    </Fact>
  );
}

/** A map that is open by itself is not among those of the world. */
const LANDS_ALONE: Record<string, string[]> = { kazakhstan: ['KZ'] };

function Hours({ raw, from, of, at }: { raw: string; from?: string; of?: string; at: LngLat }) {
  const t = useT();
  const o = t.object;
  const dataset = useDataset();
  const [open, setOpen] = useState(false);
  const week = useMemo(() => parseHours(raw), [raw]);
  const lands = useWorld()?.members.find((m) => m.id === (of ?? dataset?.id))?.countries ?? LANDS_ALONE[dataset?.id ?? ''];
  // The schedule is not in a form we can read exactly: show it as it is written.
  if (!week)
    return (
      <Fact label={o.hours} from={from}>
        {raw}
      </Fact>
    );
  const time = new Date();
  const offsets = lands ? offsetsAt(lands, at, time) : [];
  const now = openAt(week, offsets, time);
  const day = offsets.length === 1 ? today(offsets[0]!, time) : null;
  const spans = (day: (typeof week)[number]) =>
    !day.length ? o.dayOff : day.some(([a, b]) => b - a >= 1440) ? o.allDay : day.map(([a, b]) => `${clock(a)}–${clock(b)}`).join(', ');
  const always = week.every((d) => d.some(([a, b]) => b - a >= 1440));
  if (always)
    return (
      <Fact label={o.hours} from={from}>
        {o.allDay}
      </Fact>
    );
  return (
    <div className="fact">
      <dt>{o.hours}</dt>
      <dd>
        <button type="button" className="disclosure" aria-expanded={open} onClick={() => setOpen(!open)}>
          {now ? (
            <span>
              <b data-open={now.is === 'open'}>{now.is === 'open' ? o.openNow : o.closedNow}</b>
              {now.until !== null && `, ${now.is === 'open' ? o.until(clock(now.until)) : o.opens(clock(now.until))}`}
            </span>
          ) : (
            <span>{raw}</span>
          )}
          <ChevronDown size={18} aria-hidden />
        </button>
        {open && (
          <table className="week jm-num">
            <tbody>
              {week.map((d, i) => (
                <tr key={i} data-today={i === day || undefined}>
                  <th scope="row">
                    {o.days[i]}
                    {i === day && <span className="jm-sr"> ({o.today})</span>}
                  </th>
                  <td>{spans(d)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {from && <span className="cap muted small">{o.fromSource(sourceName(from))}</span>}
      </dd>
    </div>
  );
}
