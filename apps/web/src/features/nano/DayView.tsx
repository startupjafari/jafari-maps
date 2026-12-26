import type { LngLat, Overlay } from '@jafari/maps';
import { useEffect, useMemo } from 'react';
import type { DayDict } from '../../i18n/nano-day';
import { isPhone } from '../../lib/media';
import { type PinSpec, useMap, useMapColors, useOverlay, usePins } from '../../map/controller';
import type { Round } from './day-run';
import { squareAround } from './facts';
import { makeRoom } from './room';

const LATER = '#7a8699';

/** The way of a round and its numbered stops: on the map as long as the answer stands. */
export default function DayView({ round, words }: { round: Round; words: DayDict }) {
  const map = useMap();
  const colors = useMapColors();
  const line = useMemo((): Overlay => ({ type: 'line', coordinates: round.line, color: colors.route, width: 6, order: 21, outline: { color: colors.casing, width: 2 } }), [round, colors]);
  useOverlay('nano-day', round.line.length > 1 ? line : null);
  const pins = useMemo((): PinSpec[] => {
    const to = (at: LngLat) => () => map?.fitBounds(squareAround(at, 1.2), { padding: 60 });
    return [
      ...round.later.map((p, i): PinSpec => ({ key: `later-${i}`, position: p.at, label: `${p.name}, ${words.later}`, kind: 'dot', color: LATER, onClick: to(p.at) })),
      // The first ones lie above: the round begins there.
      ...round.rows.map((r, i): PinSpec => ({ key: `stop-${i}`, position: r.point.at, label: words.stop(i + 1, r.point.name), kind: 'pin', text: String(i + 1), color: r.weather?.rank === 'danger' ? '#dc2626' : undefined, onClick: to(r.point.at) })).reverse(),
    ];
  }, [round, words, map]);
  usePins(pins);
  // On a phone the way is above the card, also when the card is about a file.
  useEffect(() => {
    const card = document.querySelector('.nano__answer');
    const area = document.getElementById('map');
    if (!map || !card || !area || !isPhone()) return;
    const free = area.getBoundingClientRect().bottom - card.getBoundingClientRect().top;
    makeRoom(map, { bottom: Math.round(Math.min(area.clientHeight * 0.6, Math.max(0, free))) });
  }, [map]);
  return null;
}
