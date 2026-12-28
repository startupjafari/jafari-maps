import { Button, IconButton, Skeleton, State } from '@jafari/maps-ui';
import { CircleDot, Copy, ImageOff, MapPinOff, Rocket, Share2 } from 'lucide-react';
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
import { towards } from './geo';
import { kindIcon } from './kinds';
import { LandingFacts } from './Landing';
import { chosen, useMissions } from './missions';
import { landingOf } from './record';
import { ReportButton } from './ReportButton';
import { ruler } from './ruler';
import { SkyHere } from './SkyHere';
import { SourceFact, useLicence } from './Source';
import { FlyThere, LookAtEarth } from './Stand';
import { useAmount, useFactText } from './words';

/** Always told, and in this order: a gap in the data is an answer as well. */
const ASKED = ['diameter_m', 'area_m2', 'height_m', 'depth_m', 'rim_m', 'floor_m', 'geology', 'age', 'iron_feo', 'titanium_ti', 'origin', 'approved'] as const;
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
  const other = Object.entries(facts).filter(([k]) => !(ASKED as readonly string[]).includes(k) && k !== 'iau_type');
  const coords = `${position[1].toFixed(5)}, ${position[0].toFixed(5)}`;
  const others = [...new Set(Object.values(data.names))].filter((n) => n && n !== name);
  return (
    <>
      <div className="pad actions">
        <SaveButton position={position} name={name} />
        <ReportButton at={position} name={name} kind={kind} facts={facts} />
      </div>
      <div className="pad actions actions--few">
        <FlyThere at={position} zoom={Math.min(12, zoom)} />
        {data.class === 'crater' && across && (
          <Button icon={CircleDot} onClick={() => (ruler.set({ kind: 'crater', points: [position, towards(position, 90, across / 2, radius)] }), go({ panel: 'measure' }))}>
            {c.object.measure}
          </Button>
        )}
        <LookAtEarth at={position} />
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
        {site ? (
          <LandingFacts site={site} />
        ) : (
          <div className="fact">
            <dt>{c.coords}</dt>
            <dd className="fact__copy">
              <span className="jm-num">{place(position, 3)}</span>
              <IconButton label={t.object.copyCoords} icon={Copy} size={18} onClick={() => void copy(coords)} />
            </dd>
          </div>
        )}
        {landing && (
          <div className="fact">
            <dt>{c.object.ground}</dt>
            <dd>
              {height.loading ? <Skeleton width="50%" /> : height.data?.[0] != null ? amount(height.data[0], 'm', 0) : c.noData}
              <span className="cap muted small">{c.bodies[body]?.heights ?? c.heights}</span>
            </dd>
          </div>
        )}
        {ASKED.filter((k) => facts[k] || (!landing && applies(k, data.class))).map((k) => (
          <Fact key={k} name={k === 'diameter_m' && data.class !== 'crater' ? 'size_m' : k} fact={facts[k]} />
        ))}
        {other.map(([k, v]) => (
          <Fact key={k} name={k} fact={v} />
        ))}
        {others.length > 0 && (
          <div className="fact">
            <dt>{t.object.otherNames}</dt>
            <dd>{others.join(', ')}</dd>
          </div>
        )}
      </dl>
      <div className="section">
        {!landing && <h3>{c.object.missions}</h3>}
        {landing ? (
          list.error ? (
            <Failure error={list.error} retry={list.reload} waiting={list.waiting} />
          ) : list.loading ? (
            <ListSkeleton rows={3} />
          ) : site ? (
            <Button icon={Rocket} onClick={() => (chosen.set({ id: site.id }), go({ panel: 'missions' }))}>
              {c.object.inList}
            </Button>
          ) : (
            <p className="muted">{c.object.noRecord}</p>
          )
        ) : data.missions.length ? (
          <div className="actions actions--few">
            {data.missions.map((m) => (
              <Button key={m.id} onClick={() => (chosen.set({ id: m.id }), go({ panel: 'missions' }))}>
                {say(m.names, lang, m.id)}
              </Button>
            ))}
          </div>
        ) : (
          <p className="muted">{c.object.noMissions}</p>
        )}
        {!data.photos.length && <p className="muted">{c.object.noPhotos}</p>}
      </div>
      <SkyHere at={position} />
    </>
  );
}

/** The value, how sure it is and whose. */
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
