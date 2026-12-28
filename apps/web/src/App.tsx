import type { MapPointerEvent, PickedFeature } from '@jafari/maps';
import { Button, Mark, Note, Skeleton, State, Toaster, toast, TooltipLayer } from '@jafari/maps-ui';
import { DatabaseZap, FileUp, MonitorX, WifiOff } from 'lucide-react';
import { type DragEvent, lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { Veil } from './features/start/Veil';
import { openAuth, useAuthOpen } from './features/auth/store';
import { Boundary } from './features/Boundary';
import { closePanel } from './features/close';
import { Console, MapControls, Position, ScaleBar } from './features/console/Console';
import { NextWorld } from './features/console/NextWorld';
import { Quick } from './features/console/Quick';
import { Credits } from './features/DatasetFacts';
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
import { NanoOnMap, ON_MAP, PANELS } from './features/slots';
import { RegionNotice } from './features/world/RegionNotice';
import { t as dict, useHasDict, useT } from './i18n';
import { bodiesDict } from './i18n/bodies';
import { bodyOf, datasets, loadDatasets, useDataset, useLoad } from './lib/data';
import { explain } from './lib/errors';
import { useFormat } from './lib/format';
import { useOnline } from './lib/media';
import { usePhone } from './lib/media';
import { EMBED, go, listen, nav, toBody, useNav } from './lib/nav';
import { loadSession, onSessionEnd, session, useSession } from './lib/session';
import { settings } from './lib/settings';
import { useStore } from './lib/store';
import { frameOf, isWorld, world } from './lib/world';
import { earthWorld, framing, mapState, type PinSpec, start, stop, travel, turnBack, useMapHandlers, usePins, worldNow } from './map/controller';
import { useMe } from './map/me';

const Planet = lazy(() => import('./features/planet/Planet'));
const NotInstalled = lazy(() => import('./features/planet/NotInstalled'));
const Admin = lazy(() => import('./features/admin/Admin'));
const loadThing = () => import('./features/object/ThingSheet');
const ThingSheet = lazy(loadThing);
const loadFlyer = () => import('./features/sky/FlyerSheet');
const FlyerSheet = lazy(loadFlyer);
const TripOnMap = lazy(() => import('./features/route/Guide').then((m) => ({ default: m.TripOnMap })));
const DrillsOnMap = lazy(() => import('./features/command/DrillsOnMap'));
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
      // The map of the other body is about to come.
      if (n.body !== prev.body) return;
      if (n.camera && map && JSON.stringify(n.camera) !== JSON.stringify(prev.camera)) map.easeTo(n.camera, 300);
      if (n.body) return;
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
      } else if (e.key === 'Escape' && !document.querySelector('dialog[open], [popover=auto]:popover-open') && nav.get().panel && !mapState.get().going) closePanel();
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

/** Decides between the map and the reasons there is none. */
function Gate() {
  const t = useT();
  const { status, publicAccess, user, setup } = useSession((s) => s);
  const { list, current, error } = useStore(datasets, (s) => s);
  const body = useNav((n) => n.body);
  const missing = useStore(datasets, (x) => x.list !== null && body !== null && !x.bodies.some((d) => bodyOf(d) === body));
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
  if (missing)
    return (
      <Suspense fallback={<Splash />}>
        <NotInstalled body={body!} />
      </Suspense>
    );
  if (list && !current && !body)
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
      <Stage />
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

/** The world the address asks for, as soon as what its map needs is known. */
function useWanted() {
  const id = useNav((n) => n.body);
  const { current, bodies } = useStore(datasets, (s) => s);
  const earth = useMemo(() => (current ? earthWorld(current, datasets.get().home ?? undefined) : undefined), [current]);
  const dataset = bodies.find((d) => bodyOf(d) === id);
  const other = useLoad(id && dataset ? `${id} ${dataset.version}` : null, () => import('./features/planet/world').then((m) => m.bodyWorld(id!, dataset!)));
  return id ? { id, world: other.data, error: other.error, reload: other.reload } : { id, world: earth, error: null, reload() {} };
}

/** One map and one set of islands for every world: what is of the Earth and what is of another body changes inside them. */
function Stage() {
  const t = useT();
  const phone = usePhone();
  const container = useRef<HTMLDivElement>(null);
  const wanted = useWanted();
  const { map, world: now, going } = useStore(mapState, (s) => s);
  const here = worldNow() ? now : wanted.id;
  const { id, world, error } = wanted;
  useEffect(() => {
    const [box, at] = [container.current, worldNow()];
    if (!box) return;
    if (going) {
      // "Back" on the way.
      if (at?.id === id) turnBack();
      return;
    }
    if (error && at && at.id !== id) {
      toast(explain(error).title, { tone: 'error' });
      return toBody(at.id);
    }
    if (!world || world === at) return;
    if (!map || at?.id === world.id) return start(box, world);
    travel(box, world).catch((e: unknown) => {
      console.error('The other world did not come:', e);
      toast(bodiesDict[settings.get().language].failed, { tone: 'error' });
    });
  }, [id, world, error, map, going]);
  useEffect(() => stop, []);

  const [dropping, setDropping] = useState(false);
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
  // On the way neither world has anything to say.
  const still = !going && here === id;
  return (
    <>
      <a className="skip" href={`#${SEARCH_ID}`} onClick={(e) => (e.preventDefault(), focusSearch())}>
        {t.app.skip}
      </a>
      {EMBED ? <Whole /> : <Console earth={here === null} />}
      <main className="stage" data-going={going || undefined} {...drag}>
        <h1 className="jm-sr">{t.app.name}</h1>
        <div id="map" ref={container} className="map" />
        <MapNotices earth={here === null} failed={!worldNow() && error ? { error, retry: wanted.reload } : null} />
        {phone && <Quick />}
        {here === null ? (
          <OnEarth still={still} />
        ) : (
          <Suspense>
            <Planet key={here} body={here} still={still} />
          </Suspense>
        )}
        <Suspense>
          <NanoOnMap />
        </Suspense>
        {!EMBED && <NextWorld />}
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

function OnEarth({ still }: { still: boolean }) {
  const dataset = useDataset();
  const phone = usePhone();
  const panel = useNav((n) => n.panel);
  useMapHandlers({
    click(e) {
      if (EMBED) return;
      const f = subject(e);
      if (f) {
        sawAt(f.id, f.position ?? e.lngLat);
        go({ panel: 'object', object: f.id, q: '' });
      } else if (['object', 'thing', 'here', 'flyer'].includes(nav.get().panel ?? '')) closePanel();
    },
    contextmenu(e) {
      e.originalEvent.preventDefault();
      if (EMBED) return;
      go({ panel: 'here', here: e.lngLat });
    },
  });
  const loaded = useStore(mapState, (s) => s.loaded);
  useEffect(() => {
    if (loaded) for (const load of [loadThing, loadFlyer, ...Object.values(PANELS).map((p) => p.load)]) void load().catch(() => {});
  }, [loaded]);
  return (
    <>
      <div className="credit">
        <Position />
        {!phone && <ScaleBar />}
        <span className="credit__text">
          {dataset && <Credits dataset={dataset} onMap />}
          <LayerCredits />
        </span>
      </div>
      {phone && <ScaleBar />}
      <MapControls />
      <MapThings />
      {still && (
        <Boundary key={panel} sheet>
          <Suspense>
            <ActiveSheet />
          </Suspense>
        </Boundary>
      )}
    </>
  );
}

/** From the frame to the map itself, at the same place. */
function Whole() {
  const t = useT();
  useNav((n) => n.camera);
  return (
    <a className="whole" href={`/${location.hash}`} target="_blank" rel="noopener">
      <Mark size={20} />
      {t.app.name}
    </a>
  );
}

/** Tells a browser without graphics from an engine that failed for another reason. */
const hasGraphics = () => !!document.createElement('canvas').getContext('webgl2');

function MapNotices({ earth, failed }: { earth: boolean; failed: { error: unknown; retry(): void } | null }) {
  const t = useT();
  const online = useOnline();
  const { loaded, error } = useStore(mapState, (s) => s);
  if (error)
    return (
      <div className="stage__state">
        <State icon={MonitorX} tone="error" title={t.errors.gpu} text={hasGraphics() ? t.errors.engineText : t.errors.gpuText} />
      </div>
    );
  if (failed) {
    const { title, text } = explain(failed.error);
    return (
      <div className="stage__state">
        <State icon={WifiOff} tone="error" title={title} text={text} action={<Button onClick={failed.retry}>{t.app.retry}</Button>} />
      </div>
    );
  }
  return (
    <>
      {earth ? (
        <Veil done={loaded} />
      ) : (
        !loaded && (
          <div className="body-veil" role="status">
            <Mark size={20} />
            {t.map.drawing}
          </div>
        )
      )}
      {online && loaded && earth && <RegionNotice />}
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
  const member = useSession((s) => s.user?.id);
  usePins(
    useMemo(
      (): PinSpec[] => (position ? [{ key: 'me', position, kind: 'me', label: accuracy > 20 ? t.map.meAccuracy(f.distance(accuracy)) : t.map.me }] : []),
      [position, accuracy, t],
    ),
  );
  return (
    <>
      <LayersOnMap />
      {member && (
        <Suspense>
          <DrillsOnMap key={member} />
        </Suspense>
      )}
      {ON_MAP.map(({ id, View }) => (
        <Suspense key={id}>
          <View />
        </Suspense>
      ))}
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
  const { panel, object, thing, here, flyer } = useNav((n) => n);
  switch (panel) {
    case 'search':
      return <SearchSheet onClose={closePanel} />;
    case 'object':
      return object && <ObjectSheet id={object} onClose={closePanel} />;
    case 'thing':
      return thing && <ThingSheet thing={thing} onClose={closePanel} />;
    case 'flyer':
      return flyer && <FlyerSheet flyer={flyer} onClose={closePanel} />;
    case 'here':
      return here && <HereSheet point={here} onClose={closePanel} />;
    default: {
      const View = panel && PANELS[panel]?.View;
      return View && <View onClose={closePanel} />;
    }
  }
}
