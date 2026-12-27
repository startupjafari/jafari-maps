import type { Language, LngLat, Overlay } from '@jafari/maps';
import { Button, TextField } from '@jafari/maps-ui';
import { type FormEvent, useEffect, useMemo, useState } from 'react';
import { roadDict } from '../../i18n/nano-road';
import { num } from '../../i18n/plural';
import { isPhone } from '../../lib/media';
import { type PinSpec, useMap, useMapColors, useOverlay, usePins } from '../../map/controller';
import { squareAround } from './facts';
import { burnt, setFuel, useFuel } from './road-store';
import { makeRoom } from './room';
import './road.css';

export interface RoadPin {
  at: LngLat;
  text: string;
  label: string;
  /** The place that was looked for. */
  main?: boolean;
  color?: string;
}

/** A way, its places and the areas that can be reached: on the map as long as the answer stands. */
export default function RoadView({ line, zones, pins, dots, fuel }: { line?: readonly LngLat[]; zones?: LngLat[][][][]; pins: readonly RoadPin[]; dots?: LngLat[]; fuel?: { metres: number; lang: Language } }) {
  const map = useMap();
  const colors = useMapColors();
  useOverlay('nano-road', useMemo((): Overlay | null => (line && line.length > 1 ? { type: 'line', coordinates: [...line], color: colors.route, width: 6, order: 21, outline: { color: colors.casing, width: 2 } } : null), [line, colors]));
  useOverlay('nano-road-tolls', useMemo((): Overlay | null => (dots?.length ? { type: 'points', coordinates: dots, color: '#f59f00', width: 11, order: 22, outline: { color: colors.casing, width: 2 } } : null), [dots, colors]));
  usePins(
    useMemo(
      () => pins.map((p, i): PinSpec => ({ key: `road-${i}`, position: p.at, label: p.label, kind: p.text ? 'pin' : 'dot', text: p.text || undefined, color: p.color ?? (p.main ? '#e8590c' : undefined), onClick: () => map?.fitBounds(squareAround(p.at, 1.2), { padding: 60 }) })).reverse(),
      [pins, map],
    ),
  );
  useRoom();
  return (
    <>
      {zones?.map((z, i) => <Zone key={i} id={i} shape={z} />)}
      {fuel && <Fuel {...fuel} />}
    </>
  );
}

/** On a phone what is shown stands above the card. */
export function useRoom() {
  const map = useMap();
  useEffect(() => {
    const card = document.querySelector('.nano__answer');
    const area = document.getElementById('map');
    if (!map || !card || !area || !isPhone()) return;
    const free = area.getBoundingClientRect().bottom - card.getBoundingClientRect().top;
    makeRoom(map, { bottom: Math.round(Math.min(area.clientHeight * 0.6, Math.max(0, free))) });
  }, [map]);
}

/** The areas lie over each other: the nearer, the denser. */
function Zone({ id, shape }: { id: number; shape: LngLat[][][] }) {
  const colors = useMapColors();
  useOverlay(`nano-zone-${id}`, useMemo((): Overlay | null => (shape.length ? { type: 'fill', coordinates: shape, color: colors.route, opacity: 0.2, order: 10 + id, outline: { color: colors.route, width: 2 } } : null), [shape, colors, id]));
  return null;
}

/** What the car burns is told once by the person. */
function Fuel({ metres, lang }: { metres: number; lang: Language }) {
  const w = roadDict[lang];
  const own = useFuel((f) => f);
  const [litres, setLitres] = useState(own.litres === null ? '' : String(own.litres));
  const [price, setPrice] = useState(own.price === null ? '' : String(own.price));
  const [money, setMoney] = useState(own.money);
  const [done, setDone] = useState(false);
  const read = (s: string) => {
    const v = Number(s.replace(',', '.'));
    return s.trim() && v > 0 && v < 1e6 ? v : null;
  };
  const save = (e: FormEvent) => {
    e.preventDefault();
    setFuel({ litres: read(litres), price: read(price), money: money.trim().slice(0, 8) || own.money });
    setDone(true);
  };
  const cost = burnt(metres, own);
  return (
    <form className="road__fuel" onSubmit={save}>
      <TextField label={w.norm} inputMode="decimal" value={litres} onChange={(e) => setLitres(e.target.value)} />
      <TextField label={w.price} inputMode="decimal" value={price} onChange={(e) => setPrice(e.target.value)} />
      <TextField label={w.money} value={money} maxLength={8} onChange={(e) => setMoney(e.target.value)} />
      <Button type="submit">{w.save}</Button>
      {done && cost && (
        <p role="status">
          <strong>{w.fuel(w.litres(num(lang, cost.litres, 1)), cost.money === null ? '' : `${num(lang, cost.money)}\u00A0${own.money}`)}</strong>
        </p>
      )}
    </form>
  );
}
