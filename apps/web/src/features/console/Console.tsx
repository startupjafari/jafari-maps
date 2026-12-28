import { IconButton, Mark, toast } from '@jafari/maps-ui';
import { Bookmark, ChartColumn, CloudSun, Info, Layers, LocateFixed, Minus, Navigation2, Plus, Route, Ruler, Siren, Sparkles, type LucideIcon } from 'lucide-react';
import { type CSSProperties, type ReactNode, useState } from 'react';
import { useLang, useT, t as dict } from '../../i18n';
import { isEmpty } from '../analytics/store';
import { toggleWeather } from '../weather/quantities';
import { useForecasts } from '../weather/store';
import { nanoDict } from '../../i18n/nano';
import { openNano } from '../nano/start';
import { nano, useNano } from '../nano/store';
import { weatherDict } from '../../i18n/weather';
import { analyticsDict } from '../../i18n/analytics';
import { num } from '../../i18n/plural';
import { useDataset } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { formatCoords, inBounds, scaleBar } from '../../lib/geo';
import { go, type Panel, toggleCentre, useNav } from '../../lib/nav';
import { usePhone } from '../../lib/media';
import { createStore, useStore } from '../../lib/store';
import { cameraStore, fly, useMap } from '../../map/controller';
import { locate, useMe } from '../../map/me';
import { holdCamera } from '../route/follow';
import { Quick } from './Quick';
import { useStyleFlyout } from '../view/StyleFlyout';
import { SearchField } from '../search/SearchField';

export const MODES: readonly { id: 'route' | 'layers' | 'places' | 'measure' | 'about'; icon: LucideIcon }[] = [
  { id: 'route', icon: Route },
  { id: 'layers', icon: Layers },
  { id: 'places', icon: Bookmark },
  { id: 'measure', icon: Ruler },
  { id: 'about', icon: Info },
];

/** Where the tools of another body come: they are loaded with it. */
export const toolSlot = createStore<{ element: HTMLElement | null }>({ element: null });
const setSlot = (element: HTMLElement | null) => toolSlot.set({ element });

/** Two islands at the top: the mark with the tools, and the search field. They stay for every world, only the tools differ.
 *  On a phone they join into one strip at the bottom. */
export function Console({ earth }: { earth: boolean }) {
  const t = useT();
  const phone = usePhone();
  return (
    <footer className="console">
      <div className="tools">
        <span className="console__mark">
          <Mark size={28} />
          <span className="jm-sr">{t.app.name}</span>
        </span>
        <nav ref={setSlot} className="modes" aria-label={t.modes.label}>
          {earth && <EarthModes />}
        </nav>
        {!phone && <Quick />}
      </div>
      <SearchField />
    </footer>
  );
}

/** A tool of the island: opens its sheet and closes it. */
export function Mode({ id, icon: Icon, open }: { id: (typeof MODES)[number]['id']; icon: LucideIcon; open: boolean }) {
  const t = useT();
  return (
    <button type="button" id={`mode-${id}`} className="mode" aria-expanded={open} aria-controls={open ? 'sheet' : undefined} onClick={() => go({ panel: open ? null : (id satisfies Panel) })}>
      <Icon size={20} aria-hidden />
      <span>{t.modes[id]}</span>
    </button>
  );
}

function EarthModes() {
  const panel = useNav((n) => n.panel);
  const phone = usePhone();
  return (
    <>
      {!phone && <NanoButton tool />}
      {MODES.map(({ id, icon }) => (
        <Mode key={id} id={id} icon={icon} open={panel === id} />
      ))}
    </>
  );
}

/** At the middle of the right edge, whatever is open. Fingers zoom by themselves,
 *  so a phone keeps only the compass and the position. */
export function Controls({ beside, children }: { beside?: ReactNode; children?: ReactNode }) {
  const t = useT();
  const map = useMap();
  const phone = usePhone();
  return (
    <div className="controls" data-tips="beside">
      {!phone && (
        <div className="controls__group">
          <IconButton label={t.map.zoomIn} icon={Plus} disabled={!map} onClick={() => map?.easeTo({ zoom: map.camera().zoom + 1 }, 200)} />
          <Zoom />
          <IconButton label={t.map.zoomOut} icon={Minus} disabled={!map} onClick={() => map?.easeTo({ zoom: map.camera().zoom - 1 }, 200)} />
        </div>
      )}
      <CompassButton hideNorth={phone}>{beside}</CompassButton>
      {children}
    </div>
  );
}

/** The same with what only the Earth has. */
export function MapControls() {
  const styles = useStyleFlyout();
  const phone = usePhone();
  return (
    <Controls beside={<LocateButton />}>
      <div className="controls__group controls__modes">
        {phone && <NanoButton />}
        {styles.button}
        <WeatherButton />
        <AnalyticsButton />
        <CentreButton />
      </div>
      {styles.column}
    </Controls>
  );
}

/** Jafari Nano: the map shows what is asked for in words. It has its panel on the left, so its button is the first of the tools there;
 *  on a phone, where the tools have no room for one more, it stands with the buttons of the map. */
export function NanoButton({ tool }: { tool?: boolean }) {
  const d = nanoDict[useLang()];
  const map = useMap();
  // A sheet of another tool lies over the panel.
  const covered = useNav((n) => n.panel !== null && n.panel !== 'search');
  const on = useNano((s) => s.open) && !covered;
  const press = () => {
    if (on) return void import('../nano/show').then((m) => m.closeNano());
    if (covered) go({ panel: null });
    if (!nano.get().open) openNano();
  };
  if (!tool) return <IconButton id="mode-nano" label={d.open} icon={Sparkles} disabled={!map} aria-pressed={on} onClick={press} />;
  return (
    <button type="button" id="mode-nano" className="mode mode--nano" aria-label={d.open} aria-expanded={on} disabled={!map} onClick={press}>
      <Sparkles size={20} aria-hidden />
      <span>{d.short}</span>
    </button>
  );
}

/** Puts the weather on the map with everything to choose over it, and takes it away again. */
function WeatherButton() {
  const label = weatherDict[useLang()].title;
  const map = useMap();
  const on = useForecasts().length > 0;
  return <IconButton id="mode-weather" label={label} icon={CloudSun} disabled={!map} aria-pressed={on} onClick={toggleWeather} />;
}

function AnalyticsButton() {
  const label = analyticsDict[useLang()].title;
  const map = useMap();
  const on = useNav((n) => n.panel === 'analytics' || (n.hexes !== null && !isEmpty(n.hexes)));
  const open = useNav((n) => n.panel === 'analytics');
  return <IconButton id="mode-analytics" label={label} icon={ChartColumn} disabled={!map} aria-pressed={on} aria-expanded={open} aria-controls={open ? 'sheet' : undefined} onClick={() => go({ panel: open ? null : 'analytics' })} />;
}

/** Adds what is happening to the map and takes it away again; the rest of the map stays as it is. */
function CentreButton() {
  const t = useT();
  const map = useMap();
  const on = useNav((n) => n.events);
  return <IconButton id="mode-command" label={t.menu.command} icon={Siren} disabled={!map} aria-pressed={on} onClick={toggleCentre} />;
}

function Zoom() {
  const t = useT();
  const lang = useLang();
  const zoom = useStore(cameraStore, (c) => c.zoom.toFixed(1));
  return (
    <span className="zoom jm-num" data-tip={t.map.zoom}>
      <span className="jm-sr">{t.map.zoom} </span>
      {num(lang, Number(zoom) || 0, 1, 1).replace('-', '\u2212')}
    </span>
  );
}

export function Position() {
  const t = useT();
  const text = useStore(cameraStore, (c) => formatCoords(c.center, c.zoom > 14 ? 5 : c.zoom > 8 ? 3 : 2));
  return (
    <span className="position jm-num" data-tip={t.map.coords}>
      <span className="jm-sr">{t.map.coords} </span>
      {text}
    </span>
  );
}

export function ScaleBar() {
  const t = useT();
  const f = useFormat();
  const key = useStore(cameraStore, (c) => {
    const s = scaleBar(c.center[1], c.zoom, 96);
    return `${s.metres} ${Math.round(s.px)}`;
  });
  const [metres, px] = key.split(' ').map(Number) as [number, number];
  const label = metres >= 1000 ? f.distance(metres) : `${metres}\u00A0${t.units.m}`;
  return (
    <div className="scale" role="img" aria-label={t.map.scale(label)}>
      <span className="jm-num">{label}</span>
      <i style={{ width: px }} />
    </div>
  );
}

/** The compass with what stands in its group. */
function CompassButton({ hideNorth, children }: { hideNorth?: boolean; children?: ReactNode }) {
  const t = useT();
  const map = useMap();
  const pose = useStore(cameraStore, (c) => `${Math.round(c.bearing)} ${Math.round(c.pitch)}`);
  const [bearing, pitch] = pose.split(' ').map(Number) as [number, number];
  const level = bearing % 360 === 0 && pitch === 0;
  const compass = !(hideNorth && level);
  if (!compass && !children) return null;
  return (
    <div className="controls__group">
      {compass && (
        <IconButton
          label={t.map.north}
          icon={Navigation2}
          disabled={!map || level}
          className="compass"
          style={{ '--turn': `${-bearing}deg` } as CSSProperties}
          onClick={() => map?.easeTo({ bearing: 0, pitch: 0 }, 300)}
        />
      )}
      {children}
    </div>
  );
}

function LocateButton() {
  const t = useT();
  const map = useMap();
  const on = useMe((s) => s.position !== null);
  const dataset = useDataset();
  const [busy, setBusy] = useState(false);
  return (
    <IconButton
      label={t.map.locate}
      icon={LocateFixed}
      aria-pressed={on}
      aria-busy={busy || undefined}
      disabled={!map || busy}
      onClick={async () => {
        setBusy(true);
        const p = await locate();
        setBusy(false);
        if (!p) return;
        if (dataset && !inBounds(p, dataset.bbox)) toast(dict().geolocation.outside);
        else if (map) {
          fly(p, Math.max(15, map.camera().zoom));
          holdCamera(true);
        }
      }}
    />
  );
}
