import { Button, IconButton, Note, Select, Skeleton, State } from '@jafari/maps-ui';
import { ArrowLeft, Copy, FileText, LocateFixed, MapPin, MapPinOff } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { className } from '../../i18n/classes';
import { ApiError } from '../../lib/api';
import { nameOf } from '../../lib/catalog';
import { useDataset, useLoad } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { exact, relative } from '../../lib/freshness';
import { formatCoords, inBounds } from '../../lib/geo';
import { go, MAX_LAYERS } from '../../lib/nav';
import { useSession } from '../../lib/session';
import { copy } from '../../lib/share';
import { getRegion, isWorld } from '../../lib/world';
import { reveal } from '../../map/controller';
import { StatusTag } from '../layers/Fresh';
import { followCatalog, useCatalog } from '../layers/store';
import { useLayers } from '../places/layers';
import { Failure } from '../search/SearchSheet';
import { ToggleTile } from '../ToggleTile';
import { type EventSource, getNear, type Happening } from './model';
import { LevelTag, Rows, useRuleText, useTitle } from './parts';
import { command, openEvent, useServerNow, useWords } from './store';

export function EventDetail({ event: e, sources, back }: { event: Happening; sources: readonly EventSource[]; back: boolean }) {
  const w = useWords();
  const d = w.details;
  const t = useT();
  const lang = useLang();
  const now = useServerNow();
  const user = useSession((s) => s.user);
  const ruleText = useRuleText();
  const title = useTitle(sources)(e);
  const source = sources.find((s) => s.id === e.source);
  const original = nameOf(e.names, lang, '');
  const coords = formatCoords(e.position, 4);
  const nameOfSource = (id: string) => nameOf(sources.find((s) => s.id === id)?.names ?? {}, lang, id);
  // Shown when it is opened, and not again when its data comes anew.
  useEffect(() => reveal(e.position, { zoom: 6, force: true }), [e.id]);
  return (
    <>
      <div className="command__head">
        {back && <IconButton label={t.app.back} icon={ArrowLeft} onClick={() => openEvent(null)} />}
        <h3>{title}</h3>
      </div>
      <div className="pad actions">
        <Button icon={LocateFixed} onClick={() => reveal(e.position, { zoom: 8, force: true })}>
          {d.onMap}
        </Button>
        <Button icon={FileText} onClick={() => go({ panel: 'thing', thing: { source: e.source, id: e.object } })}>
          {d.card}
        </Button>
      </div>
      <dl className="facts">
        <div className="fact">
          <dt>{w.level}</dt>
          <dd>
            <LevelTag level={e.level} />
            {source?.rule && <span className="cap muted small">{ruleText(source.rule)}</span>}
            <span className="cap muted small">{w.rule}</span>
          </dd>
        </div>
        <div className="fact">
          <dt>{e.observed === null ? d.heard : d.observed}</dt>
          <dd>
            {exact(e.at, lang)}
            <span className="cap muted small">
              {relative(e.at, t, lang, now)}
              {e.observed === null && `. ${d.heardHint}`}
            </span>
          </dd>
        </div>
        {original && (
          <div className="fact">
            <dt>{d.original}</dt>
            <dd lang={e.names[lang] ? lang : e.names.en ? 'en' : undefined}>{original}</dd>
          </div>
        )}
        <div className="fact">
          <dt>{d.source}</dt>
          <dd>
            {nameOfSource(e.source)}
            {source && (
              <span className="cap small">
                <StatusTag status={source.status} />
              </span>
            )}
          </dd>
        </div>
        {e.also.length > 0 && (
          <div className="fact">
            <dt>{d.also}</dt>
            <dd>{e.also.map((a) => nameOfSource(a.source)).join(', ')}</dd>
          </div>
        )}
        <div className="fact">
          <dt>{d.coords}</dt>
          <dd className="fact__copy">
            <span className="jm-num">{coords}</span>
            <IconButton label={t.object.copyCoords} icon={Copy} size={18} onClick={() => void copy(coords)} />
          </dd>
        </div>
      </dl>
      <section className="section" aria-labelledby="command-near">
        <h3 id="command-near">{w.near.title}</h3>
        {user ? <Nearby event={e} /> : <p className="muted small">{w.signInText.near}</p>}
      </section>
    </>
  );
}

const RADII = ['5', '10', '25', '50', '100', '250', '500'] as const;
type Radius = (typeof RADII)[number];
/** The own layers of the organization, however many: the server takes the latest ones. */
const OWN = '*';

/** Layers of the organization and objects of the map around the event. */
function Nearby({ event: e }: { event: Happening }) {
  const w = useWords();
  const c = w.near;
  const lang = useLang();
  const f = useFormat();
  const [km, setKm] = useState<Radius>('50');
  const items = useLayers((s) => s.items);
  const own = items?.length ?? 0;
  const dataset = useDataset();
  const [asked, setAsked] = useState<readonly string[] | null>(null);
  useEffect(followCatalog, []);
  const layers = useCatalog((s) => s.catalog?.layers) ?? [];
  const places = layers.filter((l) => l.origin === 'map' && l.geometry === 'point' && !l.closed);
  // Until the user has chosen: what the organization has put on its map itself, or hospitals where it has nothing.
  const chosen = asked ?? (own ? [OWN] : places.filter((l) => l.id === 'health').map((l) => l.id));
  const toggle = (id: string) => setAsked(chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id]);
  const mapped = chosen.filter((x) => x !== OWN);
  // Alone they are chosen by the server; beside others they are named, as many as fit.
  const room = MAX_LAYERS - mapped.length;
  const ids = chosen.includes(OWN) && mapped.length ? [...(items ?? []).slice(0, room).map((l) => l.id), ...mapped] : mapped;
  const cut = chosen.includes(OWN) && mapped.length > 0 && own > room;
  const { data, error, loading, reload } = useLoad(chosen.length ? `${e.id} ${km} ${lang} ${chosen.join()} ${ids.join()}` : null, (s) => getNear(e, Number(km), ids, lang, s), { keep: true, delay: 200 });
  // Without the map of the country "nothing is near" would be a guess.
  const region = useLoad(isWorld(dataset) ? `region ${e.id}` : null, (s) => getRegion(e.position, s)).data;
  const unmapped = mapped.length > 0 && !!dataset && (region ? !region.dataset : !isWorld(dataset) && !inBounds(e.position, dataset.bbox));
  const layerName = (id: string, name: string) => name || nameOf(layers.find((l) => l.id === id)?.names ?? {}, lang, id);
  const found = data?.layers.filter((l) => l.count > 0) ?? [];
  const gone = error instanceof ApiError && error.status === 404;
  return (
    <>
      <Select<Radius> label={c.radius} value={km} options={RADII.map((r) => ({ value: r, label: f.distance(Number(r) * 1000) }))} onChange={setKm} />
      <div role="group" aria-label={c.what} className="stack stack--tight">
        <span className="jm-field__label">{c.what}</span>
        <div className="tiles">
          <ToggleTile label={c.own} checked={chosen.includes(OWN)} disabled={!own} onChange={() => toggle(OWN)} />
          {places.map((l) => (
            <ToggleTile key={l.id} label={nameOf(l.names, lang, l.id)} checked={chosen.includes(l.id)} disabled={mapped.length >= MAX_LAYERS - 1 && !chosen.includes(l.id)} onChange={() => toggle(l.id)} />
          ))}
        </div>
        {!own && <p className="muted small">{c.noOwn}</p>}
        {mapped.length >= MAX_LAYERS - 1 && <p className="muted small">{c.limit}</p>}
      </div>
      <div aria-live="polite" aria-busy={loading} className="stack">
        {!chosen.length ? null : gone ? (
          <State icon={MapPinOff} title={w.details.gone} />
        ) : error ? (
          <Failure error={error} retry={reload} />
        ) : !data ? (
          <Skeleton height={52} />
        ) : (
          <>
            {unmapped && <Note>{c.noMap}</Note>}
            {data.partial && <Note>{c.partial}</Note>}
            {(data.more || cut) && <Note>{c.more}</Note>}
            {!found.length && !unmapped && <State icon={MapPinOff} title={c.empty} text={c.emptyText} />}
            {found.map((l) => (
              <section key={l.id} className="stack stack--tight">
                <h4 className="command__near">
                  {layerName(l.id, l.name)} <span className="muted jm-num">{c.count(l.count)}</span>
                </h4>
                <div className="list--bleed">
                  <Rows label={layerName(l.id, l.name)}>
                    {l.objects.slice(0, 10).map((o, i) => {
                      const name = o.name || (o.category && l.origin === 'map' ? className(o.category, lang) : '') || c.unnamed;
                      return (
                        <li key={i}>
                          <button type="button" className="row" onClick={() => (command.set({ spot: { position: o.position, name } }), reveal(o.position, { zoom: 13 }))}>
                            <MapPin size={18} aria-hidden />
                            <span className="row__text">
                              <span className="row__title">{name}</span>
                            </span>
                            <span className="row__side jm-num">{f.distance(o.km * 1000)}</span>
                          </button>
                        </li>
                      );
                    })}
                  </Rows>
                </div>
                {l.count > 10 && l.objects.length > 0 && <p className="muted small">{c.firstOf(Math.min(10, l.objects.length), l.count)}</p>}
              </section>
            ))}
          </>
        )}
      </div>
    </>
  );
}
