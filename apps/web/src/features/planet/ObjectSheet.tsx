import { Button, IconButton, Skeleton, State } from '@jafari/maps-ui';
import { Copy, ImageOff, MapPinOff, Share2 } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { className } from '../../i18n/classes';
import { usePlace } from '../../lib/place';
import { ApiError, getElevations } from '../../lib/api';
import { type Loaded, useLoad } from '../../lib/data';
import { back, go, useNav } from '../../lib/nav';
import { copy, share } from '../../lib/share';
import { useMap, usePins, visible } from '../../map/controller';
import { SaveButton } from '../object/ObjectSheet';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { type BodyFact, type BodyObject, getObject, type Landing, type Missions, type Photo, say } from './api';
import { arrive, goTo, useBody, useWords, zoomOn } from './body';
import { kindIcon } from './kinds';
import { LandingFacts, LandingOrigin } from './Landing';
import { chosen, useMissions } from './missions';
import { More } from './More';
import { landingOf } from './record';
import { ReportButton } from './ReportButton';
import { SourceFact, useLicence } from './Source';
import { useAmount, useFactText } from './words';

/** What a card tells first, in this order. */
const ASKED = ['diameter_m', 'area_m2', 'height_m', 'depth_m', 'geology', 'age', 'iron_feo', 'titanium_ti', 'origin'] as const;
/** For those who look deeper: a gap in the data is told there as well. */
const EXACT = ['rim_m', 'floor_m', 'approved'] as const;
/** Asked of these only: the depth of a mountain is not missing, there is none. */
const HOLES = new Set(['crater', 'catena', 'vallis', 'rima']);
const RISES = new Set(['mons', 'dorsum', 'rupes', 'promontorium']);
const applies = (key: string, kind: string) => {
  if (key === 'rim_m' || key === 'floor_m') return kind === 'crater';
  if (key === 'depth_m') return HOLES.has(kind);
  if (key === 'height_m') return !HOLES.has(kind) || RISES.has(kind);
  return true;
};

const LANDING = 'landing_site';

export default function ObjectSheet({ onClose }: { onClose(): void }) {
  const id = useNav((n) => n.object);
  return id && <Card key={id} id={id} onClose={onClose} />;
}

function Card({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const c = useWords();
  const lang = useLang();
  const { id: body, dataset } = useBody();
  const { data, error, reload, waiting } = useLoad(`${body} ${dataset.version} ${id}`, (s) => getObject(body, id, s));
  const q = useNav((n) => n.q);
  const name = data ? say(data.names, lang, id) : error ? className('planet_feature', lang) : t.app.loading;
  const record = useRecord(data);
  const { site, list } = record;
  // "A landing site" would not be true of what was brought down on purpose.
  const kind = data && (site ? [site.kind, site.outcome].map((w) => say(w, lang)).filter(Boolean).join('. ') || null : list.loading ? null : className(data.class, lang));
  return (
    <Sheet
      id={`object-${id}`}
      title={name}
      heading={kind && <p className="muted">{kind}</p>}
      onBack={q ? () => back({ panel: 'search', object: null }) : undefined}
      onClose={onClose}
      actions={data && <IconButton label={t.object.share} icon={Share2} onClick={() => void share(name)} />}
    >
      {error ? (
        error instanceof ApiError && error.status === 404 ? (
          <State icon={MapPinOff} title={c.object.gone} text={c.object.goneText} />
        ) : (
          <Failure error={error} retry={reload} waiting={waiting} />
        )
      ) : data ? (
        <Facts data={data} name={name} kind={kind} record={record} />
      ) : (
        <ListSkeleton rows={6} />
      )}
    </Sheet>
  );
}

/** What the list of missions knows of a landing: the map holds only its name and place. */
function useRecord(data: BodyObject | undefined): { site: Landing | null; list: Loaded<Missions> } {
  const { radius } = useBody();
  const list = useMissions(data?.class === LANDING);
  const site = useMemo(() => (data?.class === LANDING && list.data ? landingOf(data, list.data.landings, radius) : null), [data, list.data, radius]);
  return { site, list };
}

function Facts({ data, name, kind, record: { site, list } }: { data: BodyObject; name: string; kind: string | null | undefined; record: ReturnType<typeof useRecord> }) {
  const t = useT();
  const c = useWords();
  const lang = useLang();
  const map = useMap();
  const place = usePlace();
  const { id: body, radius, dataset } = useBody();
  const amount = useAmount();
  const { position, facts } = data;
  const landing = data.class === LANDING;
  const height = useLoad(landing && dataset.terrain ? `${dataset.version} ${position}` : null, (s) => getElevations([position], dataset.id, s));
  const across = typeof facts.diameter_m?.value === 'number' ? facts.diameter_m.value : null;
  const zoom = zoomOn(across, radius);
  usePins([{ key: 'object', position, label: name, kind: 'pin', icon: kindIcon(data.class) }]);
  // Opened by a link, or by a press on the map: it moves only if the place is out of sight or the sheet lies on it.
  useEffect(() => {
    if (!map || arrive(position, zoom, radius)) return;
    // The sheet tells how much it covers after it has been laid out.
    const frame = requestAnimationFrame(() => {
      if (visible(map, position, document.getElementById('map')!.getBoundingClientRect())) return;
      // Where one has come close already, the scale is kept.
      const near = map.camera().zoom;
      goTo(position, near < 4 ? zoom : near, radius);
    });
    return () => cancelAnimationFrame(frame);
    // Once for a card: what follows is moved by hand.
  }, [map]);
  const other = Object.entries(facts).filter(([k]) => ![...ASKED, ...EXACT].some((x) => x === k) && k !== 'iau_type');
  const titled = (k: string) => (k === 'diameter_m' && data.class !== 'crater' ? 'size_m' : k);
  const coords = `${position[1].toFixed(5)}, ${position[0].toFixed(5)}`;
  const others = [...new Set(Object.values(data.names))].filter((n) => n && n !== name);
  return (
    <>
      <div className="pad actions">
        <SaveButton position={position} name={name} />
        <ReportButton at={position} name={name} kind={kind} facts={facts} />
      </div>
      {data.photos.length > 0 && (
        <div className="section">
          <h3>{c.object.photos}</h3>
          {data.photos.map((p) => (
            <Picture key={p.url} photo={p} />
          ))}
        </div>
      )}
      {site && say(site.note, lang) && <p className="pad small">{say(site.note, lang)}</p>}
      <dl className="facts">
        {site && <LandingFacts site={site} />}
        {landing && (
          <div className="fact">
            <dt>{c.object.ground}</dt>
            <dd>
              {height.loading ? <Skeleton width="50%" /> : height.data?.[0] != null ? amount(height.data[0], 'm', 0) : c.noData}
              <span className="cap muted small">{c.bodies[body]?.heights ?? c.heights}</span>
            </dd>
          </div>
        )}
        {ASKED.filter((k) => facts[k]).map((k) => (
          <Known key={k} name={titled(k)} fact={facts[k]!} />
        ))}
        {others.length > 0 && (
          <div className="fact">
            <dt>{t.object.otherNames}</dt>
            <dd>{others.join(', ')}</dd>
          </div>
        )}
        {!site && (
          <div className="fact">
            <dt>{c.coords}</dt>
            <dd className="fact__copy">
              <span className="jm-num">{place(position, 3)}</span>
              <IconButton label={t.object.copyCoords} icon={Copy} size={18} onClick={() => void copy(coords)} />
            </dd>
          </div>
        )}
      </dl>
      {data.missions.length > 0 && !landing && (
        <div className="section">
          <h3>{c.object.missions}</h3>
          <div className="actions actions--few">
            {data.missions.map((m) => (
              <Button key={m.id} onClick={() => (chosen.set({ id: m.id }), go({ panel: 'missions' }))}>
                {say(m.names, lang, m.id)}
              </Button>
            ))}
          </div>
        </div>
      )}
      {landing && list.error && <Failure error={list.error} retry={list.reload} waiting={list.waiting} />}
      {(site || !landing) && (
        <div className="section">
          <More>
            {site ? (
              <LandingOrigin site={site} />
            ) : (
              <dl className="facts facts--flush">
                {[...ASKED, ...EXACT].filter((k) => facts[k] || applies(k, data.class)).map((k) => (
                  <Fact key={k} name={titled(k)} fact={facts[k]} />
                ))}
                {other.map(([k, v]) => (
                  <Fact key={k} name={k} fact={v} />
                ))}
              </dl>
            )}
          </More>
        </div>
      )}
    </>
  );
}

/** The value and whose it is; of a mean it is said that it is one. */
function Known({ name, fact }: { name: string; fact: BodyFact }) {
  const c = useWords();
  const text = useFactText();
  return (
    <div className="fact">
      <dt>{c.facts[name] ?? name}</dt>
      <dd>
        {text(fact)}
        <span className="cap muted small">
          {fact.over && `${c.object.over[fact.over]}. `}
          {fact.source && <SourceFact source={fact.source} />}
        </span>
      </dd>
    </div>
  );
}

/** The same with how sure it is, or that nobody knows. */
function Fact({ name, fact }: { name: string; fact: BodyFact | undefined }) {
  const c = useWords();
  const text = useFactText();
  const amount = useAmount();
  return (
    <div className="fact">
      <dt>{c.facts[name] ?? name}</dt>
      <dd>
        {fact ? (
          <>
            {text(fact)}
            <span className="cap muted small">
              {fact.over && `${c.object.over[fact.over]}. `}
              {!!fact.footprint_m && `${c.object.footprint(amount(fact.footprint_m, 'm', 0))}. `}
              {fact.confidence && `${c.sure[fact.confidence]}. `}
              {fact.source && <SourceFact source={fact.source} />}
            </span>
          </>
        ) : (
          <span className="muted">{c.noData}</span>
        )}
      </dd>
    </div>
  );
}

function Picture({ photo: p }: { photo: Photo }) {
  const c = useWords();
  const licence = useLicence();
  const lang = useLang();
  const [broken, setBroken] = useState(false);
  const caption = say(p.caption, lang);
  if (broken) return <State icon={ImageOff} title={c.object.broken} text={caption} />;
  return (
    <figure className="snapshot stack stack--tight">
      <img src={p.url} alt={caption} loading="lazy" onError={() => setBroken(true)} />
      <figcaption>
        <span className="small">
          {caption}
          <span className="cap muted">
            {p.credit && `${p.credit}. `}
            {p.license && `${licence(p.license)}. `}
            {p.source && <SourceFact source={{ ...p.source, attribution: p.source.product ?? p.source.attribution }} />}
          </span>
        </span>
      </figcaption>
    </figure>
  );
}
