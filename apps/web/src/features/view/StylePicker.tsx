import type { MapStyle } from '@jafari/maps';
import { Check, Monitor, Plane, Satellite, Ship } from 'lucide-react';
import { useEffect, useId } from 'react';
import { useLang, useT } from '../../i18n';
import { flyersDict } from '../../i18n/flyers';
import { shipsDict } from '../../i18n/ships';
import { viewDict } from '../../i18n/view';
import { nameOf } from '../../lib/catalog';
import { useDataset } from '../../lib/data';
import { MAP_STYLES, toggleSky, useNav } from '../../lib/nav';
import { chooseStyle, type Settings, STYLE_FACTS, useStyle, useWantedStyle } from '../../lib/settings';
import { Fresh } from '../layers/Fresh';
import { followCatalog, useCatalog } from '../layers/store';
import { groundPictures } from './ground';
import { Looks } from './Looks';
import light from './previews/light.webp';
import midnight from './previews/midnight.webp';
import mono from './previews/mono.webp';
import satellite from './previews/satellite.webp';
import tactical from './previews/tactical.webp';
import terrain from './previews/terrain.webp';
import '../sky/sky.css';
import './view.css';

/** Taken from the map itself: apps/web/scripts/previews.mjs. */
const PREVIEWS: Record<MapStyle, string> = { midnight, light, satellite, tactical, terrain, mono };
type Choice = Settings['style'];
const CHOICES: readonly Choice[] = ['system', ...MAP_STYLES];

/** Six looks of the map with small pictures of it, and the one that follows the device. */
export function StylePicker() {
  const t = useT();
  const lang = useLang();
  const v = viewDict[lang];
  const why = useId();
  const wanted = useWantedStyle();
  const shown = useStyle();
  const dataset = useDataset();
  const { catalog, error } = useCatalog((s) => s);
  useEffect(followCatalog, []);
  // The sharpest first.
  const pictures = catalog ? groundPictures(catalog.layers).reverse() : [];
  const value = wanted === 'system' ? wanted : shown;
  const closed = (c: Choice) => c === 'satellite' && !pictures.length;

  return (
    <>
      <Looks
        label={t.view.theme}
        value={value}
        onChange={(c) => chooseStyle(c as Choice)}
        items={CHOICES.map((c) => (c === 'system' ? { id: c, label: t.view.system, icon: <Monitor size={20} /> } : { id: c, label: v.styles[c], picture: PREVIEWS[c], closed: closed(c) ? why : undefined }))}
      />
      <SkySwitches />
      {STYLE_FACTS[shown].picture &&
        pictures.map((l) => (
          <p className="muted small" key={l.id}>
            {v.picture}: {nameOf(l.names, lang, l.id)}. <Fresh time={l.time} />. {v.blurred(Math.max(l.raster!.maxZoom, l.raster!.detail?.maxZoom ?? 0))}
          </p>
        ))}
      {Object.keys(STYLE_FACTS[shown].relief).length > 0 && dataset && !dataset.terrain && <p className="muted small">{v.noHeights}</p>}
      {!pictures.length && (
        <p className="muted small" id={why}>
          {catalog && !catalog.preparing ? v.noPicture : error && error.code !== 'preparing' ? v.unknown : v.looking}
          {wanted === 'satellite' && shown !== 'satellite' && ` ${v.instead}`}
        </p>
      )}
    </>
  );
}

/** Lies over any of the looks, so each is a switch of its own. */
function SkySwitches() {
  const lang = useLang();
  const c = { ...flyersDict[lang], ships: shipsDict[lang].ships };
  const sky = useNav((n) => n.sky);
  return (
    <div className="sky-switches" role="group" aria-label={c.group}>
      {([['satellites', Satellite], ['aircraft', Plane], ['ships', Ship]] as const).map(([what, Icon]) => (
        <button key={what} type="button" role="switch" className="style" aria-checked={sky[what]} onClick={() => toggleSky(what)}>
          <i aria-hidden>
            <Icon size={20} />
          </i>
          <span>{c[what]}</span>
          {sky[what] && <Check size={16} aria-hidden />}
        </button>
      ))}
    </div>
  );
}
