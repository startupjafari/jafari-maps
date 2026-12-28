import { Button, Mark, Note, State } from '@jafari/maps-ui';
import { Earth, MonitorX, PackageOpen, WifiOff } from 'lucide-react';
import { lazy, type ReactNode, Suspense, useEffect, useRef } from 'react';
import { useT } from '../../i18n';
import { ApiError } from '../../lib/api';
import { bodyOf, datasets, useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useOnline, usePhone } from '../../lib/media';
import { go, nav, toBody, useNav } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { useStore } from '../../lib/store';
import { mapState, mount } from '../../map/controller';
import { Boundary } from '../Boundary';
import { closePanel } from '../close';
import { Quick } from '../console/Quick';
import { getBody } from './api';
import { BodyProvider, useBody, useWords, whole } from './body';
import { BodyConsole, BodyControls, BodyPosition, BodyScale } from './Console';
import { Credits } from './Credits';
import { LayersOnBody } from './LayersOnBody';
import { Legends } from './Legends';
import { RulerOnBody } from './RulerOnBody';
import { SearchProvider } from './search';
import { SunOnBody } from './SunOnBody';
import { chosen, MissionsOnBody, siteAt } from './missions';
import './planet.css';

const SHEETS = {
  search: lazy(() => import('./SearchSheet')),
  object: lazy(() => import('./ObjectSheet')),
  here: lazy(() => import('./HereSheet')),
  view: lazy(() => import('./ViewSheet')),
  layers: lazy(() => import('./LayersSheet')),
  missions: lazy(() => import('./MissionsSheet')),
  time: lazy(() => import('./TimeSheet')),
  measure: lazy(() => import('./MeasureSheet')),
  about: lazy(() => import('./AboutSheet')),
};

/** Everything of a body that is not the Earth: its own map, tools and data (docs/MOON.md). The Earth waits as it was left. */
export default function Planet({ body }: { body: string }) {
  const dataset = useStore(datasets, (s) => s.bodies).find((d) => bodyOf(d) === body);
  const c = useWords();
  const { data, error, reload } = useLoad(dataset ? `${body} ${dataset.version}` : null, (s) => getBody(body, s));
  if (!dataset || (error instanceof ApiError && error.status === 404)) return <NotInstalled body={body} />;
  if (error) {
    const { title, text } = explain(error);
    return (
      <Alone>
        <State icon={WifiOff} tone="error" title={title} text={text} action={<Retry onClick={reload} />} />
      </Alone>
    );
  }
  if (!data)
    return (
      <div className="splash" role="status">
        <Mark size={48} />
        <span className="jm-sr">{c.preparing}</span>
      </div>
    );
  return (
    <BodyProvider id={body} info={data} dataset={dataset}>
      <SearchProvider>
        <Workspace />
      </SearchProvider>
    </BodyProvider>
  );
}

const Retry = ({ onClick }: { onClick(): void }) => <Button onClick={onClick}>{useT().app.retry}</Button>;

function Alone({ children }: { children: ReactNode }) {
  const c = useWords();
  return (
    <main className="center">
      <div className="center__card">
        <span className="center__mark">
          <Mark size={32} />
        </span>
        {children}
        <Button block icon={Earth} onClick={() => toBody(null)}>
          {c.toEarth}
        </Button>
      </div>
    </main>
  );
}

/** Not an empty ball: what is missing and how it comes here. */
function NotInstalled({ body }: { body: string }) {
  const c = useWords();
  const user = useSession((s) => s.user);
  const offline = useSession((s) => s.mode === 'air-gapped');
  return (
    <Alone>
      <State icon={PackageOpen} title={c.missing(c.bodies[body]?.name ?? body)} text={c.missingText} />
      <ol className="install">
        <li>{offline ? c.install.carry : c.install.get}</li>
        <li>{c.install.put}</li>
        <li>{c.install.on}</li>
      </ol>
      <p className="muted small">
        {c.install.build} <code>jmaps {body} fetch --tier small</code>, <code>jmaps {body} build</code>
      </p>
      {isAdmin(user) ? (
        <Button block variant="primary" icon={PackageOpen} onClick={() => go({ admin: 'updates' })}>
          {c.install.open}
        </Button>
      ) : (
        <Note>{c.install.ask}</Note>
      )}
    </Alone>
  );
}

function Workspace() {
  const t = useT();
  const c = useWords();
  const { id, dataset, body, radius } = useBody();
  const phone = usePhone();
  const online = useOnline();
  const panel = useNav((n) => n.panel);
  const container = useRef<HTMLDivElement>(null);
  const { loaded, error } = useStore(mapState, (s) => s);
  useEffect(() => {
    const box = container.current;
    if (!box) return;
    return mount(
      box,
      // The engine must know how large the body is: every metre on the map comes from it.
      { ...dataset, body: { id, radius } } as typeof dataset,
      {
        click(e) {
          const { map } = mapState.get();
          const landing = map && siteAt(map, e.point, (e.originalEvent as PointerEvent).pointerType === 'mouse' ? 4 : 14);
          if (landing) return chosen.set({ id: landing.id });
          const f = e.features.find((x) => OPENS.has(x.layer) || BODY_CLASS.test(x.class));
          const p = e.lngLat;
          if (f) go({ panel: 'object', object: f.id, q: '' });
          else if (['object', 'here'].includes(nav.get().panel ?? '')) closePanel();
          else if (p.every(Number.isFinite)) go({ panel: 'here', here: p });
        },
        contextmenu(e) {
          e.originalEvent.preventDefault();
          if (e.lngLat.every(Number.isFinite)) go({ panel: 'here', here: e.lngLat });
        },
      },
      undefined,
      {
        camera: whole([0, 0], Math.min(box.clientWidth, box.clientHeight)),
        // Light words with a dark edge: they are read on every picture and every colour of a layer.
        style: 'satellite',
        set(m) {
          m.setProjection(nav.get().flat ? 'mercator' : 'globe');
          if (dataset.terrain) m.setRelief({ shading: true, surface: true, contours: false, slopes: false });
        },
      },
    );
  }, [dataset, id, radius]);
  const map = useStore(mapState, (s) => s.map);
  const flat = useNav((n) => n.flat);
  useEffect(() => map?.setProjection(flat ? 'mercator' : 'globe'), [map, flat]);
  const name = c.bodies[id]?.name ?? body.id;
  const View = panel ? SHEETS[panel as keyof typeof SHEETS] : undefined;
  return (
    <>
      <BodyConsole />
      <main className="stage">
        <h1 className="jm-sr">{`${t.app.name}: ${name}`}</h1>
        <div id="map" ref={container} className="map" />
        {error ? (
          <div className="stage__state">
            <State icon={MonitorX} tone="error" title={t.errors.gpu} text={c.engine} />
          </div>
        ) : (
          <>
            {!loaded && (
              <div className="body-veil" role="status">
                <Mark size={20} />
                {c.drawing}
              </div>
            )}
            {!online && (
              <div className="notice" role="status">
                <Note tone="warning">
                  {t.errors.offline}. {t.errors.offlineText}
                </Note>
              </div>
            )}
          </>
        )}
        <div className="credit">
          <BodyPosition />
          {!phone && <BodyScale />}
          <span className="credit__text">
            <Credits />
          </span>
        </div>
        {phone && <BodyScale />}
        <BodyControls />
        {phone && <Quick />}
        <LayersOnBody />
        <SunOnBody />
        <MissionsOnBody />
        <RulerOnBody />
        <Legends />
        <Boundary key={panel} sheet>
          <Suspense>{View && <View onClose={closePanel} />}</Suspense>
        </Boundary>
      </main>
    </>
  );
}
/** What opens a card: names of the nomenclature, landings, tracks. */
const OPENS = new Set(['poi', 'place']);
const BODY_CLASS = /^(crater|mare|mons|vallis|rima|rupes|lacus|sinus|palus|oceanus|planitia|dorsum|catena|promontorium|planet_feature|landing_site|rover_track)$/;
