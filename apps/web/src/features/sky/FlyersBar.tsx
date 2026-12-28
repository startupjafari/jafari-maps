import { Button, IconButton, Select } from '@jafari/maps-ui';
import { useMemo } from 'react';
import { Plane, Satellite, Ship, X } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { type FlyersDict, flyersDict, ownerCountry, ownerName } from '../../i18n/flyers';
import { num } from '../../i18n/plural';
import { KEY_PAGE, shipsDict } from '../../i18n/ships';
import type { ApiError } from '../../lib/api';
import type { Missing } from '../../lib/ships';
import { kindFor, SAT_KINDS } from '../../lib/flyers';
import { relative } from '../../lib/freshness';
import { toggleSky, useNav } from '../../lib/nav';
import { useMap } from '../../map/controller';
import { useNow } from '../layers/Fresh';
import { SAT_COLORS, sky, toggleKind, useSky } from './store';
import './sky.css';

export const why = (e: ApiError, c: FlyersDict) => (c.why as Record<string, string>)[e.code] ?? c.why.other;

/** What moves over the map: how much of it, which kinds, and why there is nothing. */
export function FlyersBar() {
  const { satellites, aircraft, ships } = useNav((n) => n.sky);
  return (
    <>
      {satellites && <OfSatellites />}
      {aircraft && <OfAircraft />}
      {ships && <OfShips />}
    </>
  );
}

function OfSatellites() {
  const t = useT();
  const lang = useLang();
  const c = flyersDict[lang];
  useNow();
  const { satellites: s, noSatellites: error, hidden, country } = useSky((x) => x);
  const counts = useMemo(() => {
    const n = new Map(SAT_KINDS.map((k) => [k, 0]));
    for (const x of s?.all ?? []) n.set(kindFor(x, country), n.get(kindFor(x, country))! + 1);
    return n;
  }, [s, country]);
  const countries = useMemo(
    () =>
      [...new Set(s?.all.map((x) => x.owner).filter((o) => ownerCountry(o)))]
        .map((value) => ({ value, label: ownerName(value, lang)! }))
        .sort((a, b) => a.label.localeCompare(b.label, lang)),
    [s, lang],
  );
  return (
    <section className="over" aria-label={c.satellites}>
      <Head icon={Satellite} title={s ? c.onMap(SAT_KINDS.reduce((n, k) => n + (hidden.includes(k) ? 0 : counts.get(k)!), 0)) : c.satellites} off={c.off.satellites} onOff={() => toggleSky('satellites')} />
      {s && (
        <div className="quantities sky-kinds" role="group" aria-label={c.satellites}>
          {SAT_KINDS.map((k) => (
            <button key={k} type="button" aria-pressed={!hidden.includes(k)} onClick={() => toggleKind(k)}>
              <span>
                <i style={{ background: SAT_COLORS[k] }} aria-hidden />
                {k === 'national' ? ownerName(country, lang) : c.kinds[k]}
              </span>
              <strong className="jm-num">{num(lang, counts.get(k)!)}</strong>
            </button>
          ))}
        </div>
      )}
      {countries.length > 0 && <Select label={c.country} value={country} options={countries} onChange={(v) => sky.set({ country: v })} />}
      <p className="muted small sky-said" role="status">
        {s ? `${s.fetched !== null ? c.computed(relative(s.fetched, t, lang)) : ''} ${c.press}`.trim() : error ? why(error, c) : c.loading}
      </p>
    </section>
  );
}

function OfAircraft() {
  const c = flyersDict[useLang()];
  const map = useMap();
  const { sight, noAircraft: error, far } = useSky((x) => x);
  const n = sight?.aircraft.length ?? 0;
  const text = error ? why(error, c) : !sight ? c.loading : sight.spent ? c.spent : far ? (sight.unknown ? c.gathering(sight.cells - sight.unknown, sight.cells) : c.closer) : n ? c.pressAircraft : sight.unknown ? c.partly : c.silent;
  return (
    <section className="over" aria-label={c.aircraft}>
      <Head icon={Plane} title={sight ? c.heard(n) : c.aircraft} off={c.off.aircraft} onOff={() => toggleSky('aircraft')} />
      <p className="muted small sky-said" role="status">
        {text}
      </p>
      {!error && !far && sight && !n && !sight.unknown && (
        // Most receivers are there.
        <Button variant="secondary" className="sky-europe" onClick={() => map?.flyTo({ center: [8.6, 50.1], zoom: 6, bearing: 0, pitch: 0 })}>
          {c.europe}
        </Button>
      )}
    </section>
  );
}

function OfShips() {
  const lang = useLang();
  const c = shipsDict[lang];
  const map = useMap();
  const { sea, noShips: error } = useSky((x) => x);
  const n = sea?.ships.length ?? 0;
  // One reason for the whole world, whether the Baltic is there or not.
  const missing = (error ? (error.code in c.why ? (error.code as Missing) : null) : sea?.world) ?? null;
  const said = error
    ? missing ? c.why[missing] : why(error, flyersDict[lang])
    : !sea ? flyersDict[lang].loading
    : [missing && `${c.baltic} ${c.why[missing]}`, sea.waiting && !n ? c.waiting : sea.total > n ? c.part(num(lang, n)) : missing ? null : n ? c.press : c.silent].filter(Boolean).join(' ');
  const baltic = !!missing;
  return (
    <section className="over" aria-label={c.ships}>
      <Head icon={Ship} title={sea ? c.heard(sea.total) : c.ships} off={c.off} onOff={() => toggleSky('ships')} />
      <p className="muted small sky-said" role="status">
        {said}{' '}
        {missing === 'needs_key' && (
          <a href={KEY_PAGE} target="_blank" rel="noopener noreferrer">
            {c.getKey}
          </a>
        )}
      </p>
      {sea && !n && !sea.waiting && (
        <Button variant="secondary" className="sky-europe" onClick={() => map?.flyTo({ center: baltic ? [23.5, 59.6] : [4.0, 51.95], zoom: baltic ? 6 : 9, bearing: 0, pitch: 0 })}>
          {baltic ? c.toBaltic : c.toEurope}
        </Button>
      )}
    </section>
  );
}

export function Head({ icon: Icon, title, off, onOff }: { icon: typeof Plane; title: string; off: string; onOff(): void }) {
  return (
    <div className="over__head">
      <span className="over__open sky-title">
        <Icon size={18} aria-hidden />
        <span>{title}</span>
      </span>
      <IconButton label={off} icon={X} onClick={onOff} />
    </div>
  );
}
