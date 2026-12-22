import { IconButton, Mark, toast } from '@jafari/maps-ui';
import { Bookmark, LocateFixed, Menu, Minus, Navigation2, Plus, Route, Ruler, SlidersHorizontal, type LucideIcon } from 'lucide-react';
import { type CSSProperties, useState } from 'react';
import { useLang, useT, t as dict } from '../../i18n';
import { num } from '../../i18n/plural';
import { useDataset } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { formatCoords, inBounds, scaleBar } from '../../lib/geo';
import { go, type Panel, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { cameraStore, useMap } from '../../map/controller';
import { locate, useMe } from '../../map/me';
import { SearchField } from '../search/SearchField';

const MODES: readonly { id: 'route' | 'places' | 'measure' | 'view' | 'menu'; icon: LucideIcon }[] = [
  { id: 'route', icon: Route },
  { id: 'places', icon: Bookmark },
  { id: 'measure', icon: Ruler },
  { id: 'view', icon: SlidersHorizontal },
  { id: 'menu', icon: Menu },
];

/** The one solid strip at the bottom: tools, instruments, search. Everything
 *  the user operates is here, so nothing has to float over the map. */
export function Console() {
  const t = useT();
  const panel = useNav((n) => n.panel);
  return (
    <footer className="console">
      <nav className="modes" aria-label={t.modes.label}>
        <span className="console__mark">
          <Mark size={26} />
          <span className="jm-sr">{t.app.name}</span>
        </span>
        {MODES.map(({ id, icon: Icon }) => (
          <button
            key={id}
            type="button"
            id={`mode-${id}`}
            className="mode"
            aria-expanded={panel === id}
            aria-controls={panel === id ? 'sheet' : undefined}
            onClick={() => go({ panel: panel === id ? null : (id satisfies Panel) })}
          >
            <Icon size={20} aria-hidden />
            <span>{t.modes[id]}</span>
          </button>
        ))}
      </nav>
      <Instruments />
      <SearchField />
    </footer>
  );
}

function Instruments() {
  const t = useT();
  const map = useMap();
  return (
    <div className="instruments">
      <Position />
      <ScaleBar />
      <div className="instruments__keys">
        <CompassButton />
        <LocateButton />
        <IconButton label={t.map.zoomOut} icon={Minus} disabled={!map} onClick={() => map?.easeTo({ zoom: map.camera().zoom - 1 }, 200)} />
        <Zoom />
        <IconButton label={t.map.zoomIn} icon={Plus} disabled={!map} onClick={() => map?.easeTo({ zoom: map.camera().zoom + 1 }, 200)} />
      </div>
    </div>
  );
}

function Zoom() {
  const t = useT();
  const lang = useLang();
  const zoom = useStore(cameraStore, (c) => c.zoom.toFixed(1));
  return (
    <span className="zoom jm-num" data-tip={t.map.zoom}>
      <span className="jm-sr">{t.map.zoom} </span>
      {num(lang, Number(zoom), 1, 1)}
    </span>
  );
}

function Position() {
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

export function CompassButton({ hideNorth }: { hideNorth?: boolean }) {
  const t = useT();
  const map = useMap();
  const pose = useStore(cameraStore, (c) => `${Math.round(c.bearing)} ${Math.round(c.pitch)}`);
  const [bearing, pitch] = pose.split(' ').map(Number) as [number, number];
  const level = bearing % 360 === 0 && pitch === 0;
  if (hideNorth && level) return null;
  return (
    <IconButton
      label={t.map.north}
      icon={Navigation2}
      disabled={!map || level}
      className="compass"
      style={{ '--turn': `${-bearing}deg` } as CSSProperties}
      onClick={() => map?.easeTo({ bearing: 0, pitch: 0 }, 300)}
    />
  );
}

export function LocateButton() {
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
        else map?.flyTo({ center: p, zoom: Math.max(15, map.camera().zoom) });
      }}
    />
  );
}
