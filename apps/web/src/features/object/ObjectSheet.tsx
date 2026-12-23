import type { LngLat } from '@jafari/maps';
import { Button, IconButton, Note, Skeleton, State, toast } from '@jafari/maps-ui';
import { Bookmark, BookmarkCheck, ChevronDown, Copy, MapPinOff, Route, Share2 } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { t as dict, useLang, useT } from '../../i18n';
import { className } from '../../i18n/classes';
import { ApiError, type FeatureCard, getFeature, reverse } from '../../lib/api';
import { can, useDataset, useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { formatCoords } from '../../lib/geo';
import { clock, DATASET_UTC_OFFSET, openNow, parseHours } from '../../lib/hours';
import { back, useNav } from '../../lib/nav';
import { copy, share } from '../../lib/share';
import { type PinSpec, reveal, useMap, usePins } from '../../map/controller';
import { addPlace, placeAt, removePlace, usePlaces } from '../places/store';
import { routeWith } from '../route/store';
import { Failure } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { ElevationFact } from './ElevationFact';

export function ObjectSheet({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const lang = useLang();
  const dataset = useDataset();
  const map = useMap();
  const q = useNav((n) => n.q);
  const { data, error, reload } = useLoad(dataset && `${dataset.id} ${dataset.version} ${id} ${lang}`, (s) => getFeature(dataset!.id, id, lang, s));

  // Opened from a link: the camera may be elsewhere or absent.
  const shown = useRef<string | null>(null);
  useEffect(() => {
    if (!data || !map || shown.current === id) return;
    shown.current = id;
    reveal(data.position, { bbox: data.bbox });
  }, [data, map, id]);

  const kind = data ? className(data.class, lang) : '';
  const name = data?.name || kind;
  usePins(useMemo((): PinSpec[] => (data ? [{ key: data.id, position: data.position, label: name, kind: 'pin' }] : []), [data, name]));

  const onBack = q ? () => back({ panel: 'search', object: null }) : undefined;
  if (error)
    return (
      <Sheet id={id} title={t.errors.server} onClose={onClose} onBack={onBack}>
        {error instanceof ApiError && error.status === 404 ? (
          <State icon={MapPinOff} title={t.object.gone} text={t.object.goneText} />
        ) : (
          <Failure error={error} retry={reload} />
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
      <PointActions position={data.position} name={name} />
      <Facts data={data} />
    </Sheet>
  );
}

function PointActions({ position, name }: { position: LngLat; name: string }) {
  const t = useT();
  return (
    <div className="pad actions">
      <Button variant="primary" icon={Route} onClick={() => routeWith('to', position, name)}>
        {t.object.route}
      </Button>
      <SaveButton position={position} name={name} />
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

function Fact({ label, children, copyText, copyLabel }: { label: string; children: ReactNode; copyText?: string; copyLabel?: string }) {
  return (
    <div className="fact">
      <dt>{label}</dt>
      {copyText ? (
        <dd className="fact__copy">
          <span>{children}</span>
          <IconButton label={copyLabel ?? label} icon={Copy} size={18} onClick={() => void copy(copyText)} />
        </dd>
      ) : (
        <dd>{children}</dd>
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
  const height = measureOf(a.height);
  const others = [...new Set(['local', 'kk', 'ru', 'en'].filter((l) => l !== lang).map((l) => data.names[l]))].filter((n) => n && n !== data.name);
  const coords = formatCoords(data.position);
  // The card knows only the address tags of the object itself, in the local language.
  // The search index also takes them from the building around it, and translates.
  const dataset = useDataset();
  const near = useLoad(can(dataset, 'search') ? `${dataset!.id} ${data.id} ${lang}` : null, (s) => reverse(data.position, lang, dataset!.id, 20, s));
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
        {a.opening_hours && <Hours raw={a.opening_hours} />}
        {phones.length > 0 && (
          <Fact label={o.phone}>
            {phones.map((p) => (
              <a key={p} className="link jm-num" href={`tel:${p.replace(/[^\d+]/g, '')}`}>
                {p}
              </a>
            ))}
          </Fact>
        )}
        {site && (
          <Fact label={o.website}>
            <a className="link" href={site.href} target="_blank" rel="noopener noreferrer nofollow">
              {site.hostname.replace(/^www\./, '')}
            </a>
          </Fact>
        )}
        {email && (
          <Fact label={o.email}>
            <a className="link" href={`mailto:${email}`}>
              {email}
            </a>
          </Fact>
        )}
        {population > 0 && <Fact label={o.population}>{o.people(population)}</Fact>}
        {/* A surveyed height beats the model, and two numbers would only raise questions. */}
        {ele !== null ? <Fact label={o.elevation}>{`${f.number(ele)}\u00A0${t.units.m}`}</Fact> : <ElevationFact point={data.position} />}
        {height !== null && <Fact label={o.height}>{`${f.number(height, 1)}\u00A0${t.units.m}`}</Fact>}
        {a['building:levels'] && <Fact label={o.levels}>{a['building:levels']}</Fact>}
        {a.cuisine && <Fact label={o.cuisine}>{split(a.cuisine).join(', ').replace(/_/g, ' ')}</Fact>}
        {a.brand && a.brand !== data.name && <Fact label={o.brand}>{a.brand}</Fact>}
        {a.operator && a.operator !== data.name && <Fact label={o.operator}>{a.operator}</Fact>}
        {a.ref && <Fact label={o.ref}>{a.ref}</Fact>}
        {others.length > 0 && <Fact label={o.otherNames}>{others.join(', ')}</Fact>}
        <Fact label={o.coords} copyText={coords} copyLabel={o.copyCoords}>
          <span className="jm-num">{coords}</span>
        </Fact>
      </dl>
      <div className="pad">
        <Note>{o.unverified}</Note>
      </div>
    </>
  );
}

function Hours({ raw }: { raw: string }) {
  const t = useT();
  const o = t.object;
  const dataset = useDataset();
  const [open, setOpen] = useState(false);
  const week = useMemo(() => parseHours(raw), [raw]);
  const offset = dataset ? DATASET_UTC_OFFSET[dataset.id] : undefined;
  // The schedule is not in a form we can read exactly: show it as it is written.
  if (!week) return <Fact label={o.hours}>{raw}</Fact>;
  const now = offset === undefined ? null : openNow(week, offset, new Date());
  const spans = (day: (typeof week)[number]) =>
    !day.length ? o.dayOff : day.some(([a, b]) => b - a >= 1440) ? o.allDay : day.map(([a, b]) => `${clock(a)}–${clock(b)}`).join(', ');
  const always = week.every((d) => d.some(([a, b]) => b - a >= 1440));
  if (always) return <Fact label={o.hours}>{o.allDay}</Fact>;
  return (
    <div className="fact">
      <dt>{o.hours}</dt>
      <dd>
        <button type="button" className="disclosure" aria-expanded={open} onClick={() => setOpen(!open)}>
          {now ? (
            <span>
              <b data-open={now.open}>{now.open ? o.openNow : o.closedNow}</b>
              {now.until !== null && `, ${now.open ? o.until(clock(now.until)) : o.opens(clock(now.until))}`}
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
                <tr key={i} data-today={i === now?.day || undefined}>
                  <th scope="row">
                    {o.days[i]}
                    {i === now?.day && <span className="jm-sr"> ({o.today})</span>}
                  </th>
                  <td>{spans(d)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </dd>
    </div>
  );
}
