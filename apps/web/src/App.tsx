import type { MapPointerEvent, PickedFeature } from '@jafari/maps';
import { Button, Mark, Note, Skeleton, State, Toaster, toast, TooltipLayer } from '@jafari/maps-ui';
import { DatabaseZap, FileUp, MonitorX, WifiOff } from 'lucide-react';
import { type DragEvent, lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { openAuth, useAuthOpen } from './features/auth/store';
import { Boundary } from './features/Boundary';
import { Console, MapControls, Position, ScaleBar } from './features/console/Console';
import { Quick } from './features/console/Quick';
import { Credits } from './features/DatasetFacts';
import { ForecastBar } from './features/forecast/ForecastBar';
import { LayerCredits } from './features/layers/LayerCredits';
import { LayersOnMap } from './features/layers/LayersOnMap';
import { MeasureOverlay } from './features/measure/MeasureOverlay';
import { HereSheet } from './features/object/HereSheet';
import { ObjectSheet } from './features/object/ObjectSheet';
import { sawAt } from './features/object/seen';
import { OPENS } from './features/object/subject';
import { openFiles } from './features/places/actions';
import { PlacesOnMap } from './features/places/PlacesOnMap';
import { useTrip } from './features/route/follow';
import { OptionsProvider } from './features/search/options';
import { focusSearch, SEARCH_ID } from './features/search/SearchField';
import { SearchSheet } from './features/search/SearchSheet';
import { RegionNotice } from './features/world/RegionNotice';
import { t as dict, useHasDict, useT } from './i18n';
import { datasets, loadDatasets, useDataset } from './lib/data';
import { explain } from './lib/errors';
import { useFormat } from './lib/format';
import { useOnline } from './lib/media';
import { usePhone } from './lib/media';
import { go, listen, nav, useNav } from './lib/nav';
import { loadSession, onSessionEnd, session, useSession } from './lib/session';
import { useStore } from './lib/store';
import { frameOf, isWorld, world } from './lib/world';
import { framing, mapState, mount, type PinSpec, usePins } from './map/controller';
import { useMe } from './map/me';

const Admin = lazy(() => import('./features/admin/Admin'));
/** Loaded on demand and, once the map is up, ahead of demand (see Workspace). */
const chunks = {
  route: () => import('./features/route/RouteSheet'),
  layers: () => import('./features/layers/LayersSheet'),
  thing: () => import('./features/object/ThingSheet'),
  stats: () => import('./features/statistics/StatisticsSheet'),
  places: () => import('./features/places/PlacesSheet'),
  measure: () => import('./features/measure/MeasureSheet'),
  view: () => import('./features/view/ViewSheet'),
  about: () => import('./features/about/AboutSheet'),
};
const RouteSheet = lazy(chunks.route);
const LayersSheet = lazy(chunks.layers);
const ThingSheet = lazy(chunks.thing);
const StatisticsSheet = lazy(chunks.stats);
const PlacesSheet = lazy(chunks.places);
const MeasureSheet = lazy(chunks.measure);
const ViewSheet = lazy(chunks.view);
const AboutSheet = lazy(chunks.about);
const TripOnMap = lazy(() => import('./features/route/Guide').then((m) => ({ default: m.TripOnMap })));
const AuthDialog = lazy(() => import('./features/auth/AuthForm').then((m) => ({ default: m.AuthDialog })));
const AuthForm = lazy(() => import('./features/auth/AuthForm').then((m) => ({ default: m.AuthForm })));

const subject = (e: MapPointerEvent): PickedFeature | undefined => e.features.find((f) => OPENS.has(f.layer) && /^[nwro]\d+$/.test(f.id));

export function App() {
  const ready = useHasDict();
  const admin = useNav((n) => n.admin);
  return ready ? (
    <>
      <Boot />
      {/* The map stays mounted under the admin pages: coming back is instant. */}
      <div className="app">
        <Gate />
      </div>
      {admin && (
        <Suspense>
          <Admin tab={admin} />
        </Suspense>
      )}
      <Overlays />
    </>
  ) : (
    <Splash />
  );
}

const Splash = () => (
  <div className="splash">
    <Mark size={48} />
  </div>
);

function Overlays() {
  const t = useT();
  const auth = useAuthOpen();
  return (
    <>
      {auth && (
        <Suspense>
          <AuthDialog />
        </Suspense>
      )}
      <Toaster closeLabel={t.app.close} />
      <TooltipLayer />
    </>
  );
}

/** Session, datasets, global keys. Renders nothing. */
function Boot() {
  useEffect(() => {
    onSessionEnd(() => {
      toast(dict().auth.expired, { tone: 'error' });
      openAuth();
    });
    void loadSession();
    return listen((n, prev) => {
      const { map } = mapState.get();
      if (n.camera && map && JSON.stringify(n.camera) !== JSON.stringify(prev.camera)) map.easeTo(n.camera, 300);
      const { list, current } = datasets.get();
      const d = n.dataset && n.dataset !== current?.id ? list?.find((x) => x.id === n.dataset) : null;
      const country = isWorld(current) && world.get().info?.members.find((m) => m.id === d?.id);
      if (country) {
        // The map stays: the address only names a part of it.
        if (n.dataset !== prev.dataset && !n.camera) map?.fitBounds(frameOf(country), { padding: framing(32) });
      } else if (d) datasets.set({ current: d, home: null });
    });
  }, []);
  // What the server lists depends on who asks.
  const status = useSession((s) => s.status);
  const user = useSession((s) => s.user?.id ?? null);
  useEffect(() => {
    if (status === 'ready') void loadDatasets(nav.get().dataset);
  }, [status, user]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
      const typing = e.target instanceof HTMLElement && e.target.closest('input, textarea, dialog, [role=listbox]');
      if (e.key === '/' && !typing && !nav.get().admin) {
        e.preventDefault();
        focusSearch();
      } else if (e.key === 'Escape' && !document.querySelector('dialog[open], [popover=auto]:popover-open') && nav.get().panel) closePanel();
    };
    addEventListener('keydown', onKey);
    return () => removeEventListener('keydown', onKey);
  }, []);
  // iOS keeps the layout height under its keyboard; follow the visible part.
  useEffect(() => {
    const v = window.visualViewport;
    if (!v) return;
    const fit = () => document.documentElement.style.setProperty('--jm-vh', v.scale > 1.01 ? '100dvh' : `${v.height}px`);
    fit();
    v.addEventListener('resize', fit);
    return () => v.removeEventListener('resize', fit);
  }, []);
  return null;
}

function closePanel() {
  const { panel } = nav.get();
  go({ panel: null, object: null, thing: null, here: null });
  // Focus must not fall to the page body with the sheet it was in.
  (document.getElementById(`mode-${panel}`) ?? document.querySelector<HTMLElement>('#map [tabindex]'))?.focus({ preventScroll: true });
}

/** Decides between the map and the reasons there is none. */
function Gate() {
  const t = useT();
  const { status, publicAccess, user, setup } = useSession((s) => s);
  const { list, current, error } = useStore(datasets, (s) => s);
  const offline = status === 'offline' || error?.code === 'offline';
  useEffect(() => {
    if (!offline) return;
    // The connection is back: nobody has to press the button.
    const again = () => (session.get().status === 'offline' ? void loadSession() : void loadDatasets(nav.get().dataset));
    addEventListener('online', again);
    return () => removeEventListener('online', again);
  }, [offline]);
  if (offline)
    return (
      <Center>
        <State
          icon={WifiOff}
          tone="error"
          title={t.errors.offline}
          text={t.errors.offlineText}
          action={<Button onClick={() => (status === 'offline' ? void loadSession() : void loadDatasets(nav.get().dataset))}>{t.app.retry}</Button>}
        />
      </Center>
    );
  if (status === 'ready' && !user && !publicAccess)
    return (
      <Center>
        <h1>{setup ? t.auth.setup : t.auth.closed}</h1>
        {!setup && <p className="muted">{t.auth.closedText}</p>}
        <Suspense fallback={<Skeleton height={44} />}>
          <AuthForm />
        </Suspense>
      </Center>
    );
  if (error) {
    const { title, text } = explain(error);
    return (
      <Center>
        <State tone="error" icon={WifiOff} title={title} text={text} action={<Button onClick={() => void loadDatasets(nav.get().dataset)}>{t.app.retry}</Button>} />
      </Center>
    );
  }
  if (list && !current)
    return (
      <Center>
        <State
          icon={DatabaseZap}
          title={t.errors.noData}
          text={t.errors.noDataText}
          action={!user && <Button onClick={openAuth}>{setup ? t.auth.setup : t.menu.signIn}</Button>}
        />
      </Center>
    );
  return (
    <OptionsProvider>
      <Workspace />
    </OptionsProvider>
  );
}

function Center({ children }: { children: React.ReactNode }) {
  return (
    <main className="center">
      <div className="center__card">
        <span className="center__mark">
          <Mark size={32} />
        </span>
        {children}
      </div>
    </main>
  );
}

function Workspace() {
  const t = useT();
  const dataset = useDataset();
  const phone = usePhone();
  const panel = useNav((n) => n.panel);
  const container = useRef<HTMLDivElement>(null);
  const [dropping, setDropping] = useState(false);
  useEffect(() => {
    if (!container.current || !dataset) return;
    return mount(container.current, dataset, {
      click(e) {
        const f = subject(e);
        if (f) {
          sawAt(f.id, f.position ?? e.lngLat);
          go({ panel: 'object', object: f.id, q: '' });
        }
        else if (['object', 'thing', 'here'].includes(nav.get().panel ?? '')) closePanel();
      },
      contextmenu(e) {
        e.originalEvent.preventDefault();
        go({ panel: 'here', here: e.lngLat });
      },
    }, datasets.get().home ?? undefined);
  }, [dataset]);

  const loaded = useStore(mapState, (s) => s.loaded);
  useEffect(() => {
    if (loaded) for (const load of Object.values(chunks)) void load().catch(() => {});
  }, [loaded]);

  const drag = {
    onDragOver(e: DragEvent) {
      if (!e.dataTransfer.types.includes('Files')) return;
      e.preventDefault();
      setDropping(true);
    },
    onDragLeave(e: DragEvent) {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false);
    },
    onDrop(e: DragEvent) {
      e.preventDefault();
      setDropping(false);
      void openFiles([...e.dataTransfer.files]);
    },
  };
  return (
    <>
      <a className="skip" href={`#${SEARCH_ID}`} onClick={(e) => (e.preventDefault(), focusSearch())}>
        {t.app.skip}
      </a>
      <Console />
      <main className="stage" {...drag}>
        <h1 className="jm-sr">{t.app.name}</h1>
        <div id="map" ref={container} className="map" />
        <MapNotices />
        <ForecastBar />
        <div className="credit">
          <Position />
          {!phone && <ScaleBar />}
          <span className="credit__text">{dataset && <Credits dataset={dataset} onMap />}
            <LayerCredits /></span>
        </div>
        {phone && <ScaleBar />}
        <MapControls />
        {phone && <Quick />}
        <MapThings />
        <Boundary key={panel} sheet>
          <Suspense>
            <ActiveSheet />
          </Suspense>
        </Boundary>
        {dropping && (
          <div className="drop">
            <FileUp size={28} aria-hidden />
            {t.layers.drop}
          </div>
        )}
      </main>
    </>
  );
}

/** Tells a browser without graphics from an engine that failed for another reason. */
const hasGraphics = () => !!document.createElement('canvas').getContext('webgl2');

function MapNotices() {
  const t = useT();
  const online = useOnline();
  const { loaded, error } = useStore(mapState, (s) => s);
  if (error)
    return (
      <div className="stage__state">
        <State icon={MonitorX} tone="error" title={t.errors.gpu} text={hasGraphics() ? t.errors.engineText : t.errors.gpuText} />
      </div>
    );
  return (
    <>
      {!loaded && (
        <div className="veil" role="status">
          <span className="veil__text">
            <Skeleton width={120} height={4} />
            {t.map.drawing}
          </span>
        </div>
      )}
      {online && loaded && <RegionNotice />}
      {!online && (
        <div className="notice" role="status">
          <Note tone="warning">
            {t.errors.offline}. {t.errors.offlineText}
          </Note>
        </div>
      )}
    </>
  );
}

/** What stays on the map regardless of the open sheet. */
function MapThings() {
  const t = useT();
  const f = useFormat();
  const panel = useNav((n) => n.panel);
  const { position, accuracy } = useMe((s) => s);
  const going = useTrip((x) => x !== null);
  usePins(
    useMemo(
      (): PinSpec[] => (position ? [{ key: 'me', position, kind: 'me', label: accuracy > 20 ? t.map.meAccuracy(f.distance(accuracy)) : t.map.me }] : []),
      [position, accuracy, t],
    ),
  );
  return (
    <>
      <LayersOnMap />
      <PlacesOnMap quiet={panel === 'measure'} />
      <MeasureOverlay editable={panel === 'measure'} />
      {going && (
        <Suspense>
          <TripOnMap />
        </Suspense>
      )}
    </>
  );
}

function ActiveSheet() {
  const { panel, object, thing, here } = useNav((n) => n);
  switch (panel) {
    case 'search':
      return <SearchSheet onClose={closePanel} />;
    case 'object':
      return object && <ObjectSheet id={object} onClose={closePanel} />;
    case 'thing':
      return thing && <ThingSheet thing={thing} onClose={closePanel} />;
    case 'here':
      return here && <HereSheet point={here} onClose={closePanel} />;
    case 'route':
      return <RouteSheet onClose={closePanel} />;
    case 'measure':
      return <MeasureSheet onClose={closePanel} />;
    case 'layers':
      return <LayersSheet onClose={closePanel} />;
    case 'stats':
      return <StatisticsSheet onClose={closePanel} />;
    case 'places':
      return <PlacesSheet onClose={closePanel} />;
    case 'view':
      return <ViewSheet onClose={closePanel} />;
    case 'about':
      return <AboutSheet onClose={closePanel} />;
    default:
      return null;
  }
}
