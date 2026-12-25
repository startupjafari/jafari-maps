import { sunAt } from '@jafari/maps';
import { Range, Segmented, TextField } from '@jafari/maps-ui';
import { useEffect, useState, useSyncExternalStore } from 'react';
import { useLang } from '../../i18n';
import { atmosphereDict } from '../../i18n/atmosphere';
import { STYLE_FACTS, useSettings, useStyle } from '../../lib/settings';
import { useStore } from '../../lib/store';
import { cameraStore, useMap } from '../../map/controller';
import { followCatalog, useCatalog } from '../layers/store';
import { ToggleTile } from '../ToggleTile';
import { chooseSun, dayPicture, local, moment, moveSun, nightPicture, setSky, SHADOW_ZOOM, SPIN, SPIN_ZOOM, spinning, useSun } from './store';

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const useCalm = () =>
  useSyncExternalStore(
    (f) => (calm.addEventListener('change', f), () => calm.removeEventListener('change', f)),
    () => calm.matches,
  );

const clock = (minutes: number) => `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;

function Moment({ time }: { time: number }) {
  const a = atmosphereDict[useLang()];
  const { day, minutes } = local(time);
  // A date that is being typed is no date for a while.
  const [draft, setDraft] = useState(day);
  useEffect(() => setDraft(day), [day]);
  const bad = moment(draft, minutes) === null;
  return (
    <>
      <TextField
        label={a.date}
        type="date"
        min="1900-01-02"
        max="2099-12-30"
        value={draft}
        error={bad ? a.badDate : undefined}
        onChange={(e) => {
          setDraft(e.target.value);
          const at = moment(e.target.value, minutes);
          if (at !== null) moveSun(at);
        }}
      />
      <Range label={a.time} value={minutes} min={0} max={1439} step={1} text={clock(minutes)} onChange={(m) => moveSun(moment(day, m) ?? time)} />
      <p className="muted small">{a.clock}</p>
    </>
  );
}

/** A part of the sheet "View". */
export function SkySection() {
  const a = atmosphereDict[useLang()];
  const map = useMap();
  const s = useSettings((x) => x);
  const { choice, time } = useSun();
  const { catalog, error } = useCatalog((x) => x);
  useEffect(followCatalog, []);
  // Without a map to see them on, the tile says what is missing.
  const flat = useStore(cameraStore, (c) => c.zoom < SHADOW_ZOOM || c.pitch < 2);
  const low = useStore(cameraStore, (c) => choice !== 'off' && sunAt(new Date(time ?? Date.now())).elevation(c.center) < 3);
  const near = useStore(cameraStore, (c) => c.zoom >= SPIN_ZOOM);
  const on = useStore(spinning, (x) => x.on);
  const reduced = useCalm();
  const satellite = STYLE_FACTS[useStyle()].picture;
  const globe = s.projection === 'globe';
  const economy = s.profile === 'performance';

  const day = dayPicture(catalog?.layers);
  const night = nightPicture(catalog?.layers);
  const known = !!catalog && !catalog.preparing;
  const lost = !!error && error.code !== 'preparing';
  /** Why something of the globe cannot be had now. */
  const why = globe ? (economy ? a.economy : undefined) : a.onGlobe;
  const noPicture = !globe ? a.onGlobe : satellite ? a.ofStyle : day ? undefined : known ? a.absent : lost ? a.unknown : a.asking;
  const noShadows = economy ? a.economy : choice === 'off' ? a.needsSun : !s.buildings3d || !s.groups.buildings ? a.needsBuildings : undefined;
  const noSpin = why ?? (reduced ? a.still : near && !on ? a.farther : undefined);

  return (
    <div className="section">
      <h3>{a.title}</h3>
      <Segmented label={a.sun} value={choice} onChange={chooseSun} options={(['off', 'now', 'at'] as const).map((v) => ({ value: v, label: a.suns[v] }))} />
      <p className="muted small">{a.about[choice]}</p>
      {choice === 'at' && time !== null && <Moment time={time} />}
      {globe && choice !== 'off' && (night || known) && <p className="muted small">{night ? a.lights(night.time?.observed != null ? new Date(night.time.observed).getUTCFullYear() : null) : a.noLights}</p>}
      <div className="tiles" role="group" aria-label={a.ground}>
        <ToggleTile
          label={a.shadows}
          hint={noShadows ?? (low ? a.lowSun : flat ? a.tilt : undefined)}
          checked={s.atmosphere.shadows && !noShadows}
          disabled={!!noShadows}
          onChange={(shadows) => setSky({ shadows })}
        />
      </div>
      <div className="tiles" role="group" aria-label={a.globe}>
        <ToggleTile label={a.haze} hint={why} checked={s.atmosphere.haze && !why} disabled={!!why} onChange={(haze) => setSky({ haze })} />
        <ToggleTile label={a.stars} hint={why} checked={s.atmosphere.stars && !why} disabled={!!why} onChange={(stars) => setSky({ stars })} />
        <ToggleTile label={a.picture} hint={noPicture} checked={globe && (satellite || (s.atmosphere.picture && !!day))} disabled={!!noPicture} onChange={(picture) => setSky({ picture })} />
        <ToggleTile
          label={a.spin}
          hint={noSpin}
          checked={on && !noSpin}
          disabled={!!noSpin}
          onChange={(turn) => {
            map?.setSpin(turn ? SPIN : 0);
            spinning.set({ on: turn });
          }}
        />
      </div>
    </div>
  );
}

/** For "About": the catalogue asks to be named wherever its stars are shown. */
export function StarCredit() {
  const a = atmosphereDict[useLang()];
  return (
    <div className="section" id="star-credit">
      <h3>{a.starsFrom}</h3>
      <p className="muted small wrap">
        <a className="link" href="https://doi.org/10.3847/1538-3881/ac686d" target="_blank" rel="noopener noreferrer">
          {a.starsText}
        </a>
      </p>
    </div>
  );
}
