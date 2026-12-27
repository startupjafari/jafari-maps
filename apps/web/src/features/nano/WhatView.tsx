import type { LngLat, PickedFeature } from '@jafari/maps';
import { Navigation } from 'lucide-react';
import { createElement, useRef } from 'react';
import { t } from '../../i18n';
import { CLASS_KEYS, className } from '../../i18n/classes';
import { nearDict } from '../../i18n/nano-near';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { getElevations, getFeature, isAbort, nearestSettlement, reverse } from '../../lib/api';
import { datasets } from '../../lib/data';
import { formatCoords } from '../../lib/geo';
import { useMapClick } from '../../map/controller';
import { routeWith } from '../route/store';
import NearView from './NearView';
import { closeNano } from './show';
import type { Answer, Doing } from './turns';

/** What stands at a point that was pressed: from the card of the map, never guessed. */
async function whatAt(at: LngLat, under: readonly PickedFeature[], d: Doing): Promise<Answer> {
  const { lang, signal } = d;
  const w = nearDict[lang];
  const f = makeFormat(lang, t().units);
  const dataset = datasets.get().current!;
  const none = <T,>(e: unknown): T | null => {
    if (isAbort(e)) throw e;
    return null;
  };
  const [hits, height, town] = await Promise.all([
    reverse(at, lang, dataset.id, 3, signal).catch((e) => none<never[]>(e)),
    getElevations([at], dataset.id, signal).then((h) => h[0] ?? null, (e) => none<number>(e)),
    nearestSettlement(at, lang, dataset.id, signal).catch((e) => none<never>(e)),
  ]);
  const known = under.filter((x) => /^[nwr][1-9]/.test(x.id));
  const drawn = known.find((x) => x.layer === 'poi' || x.layer === 'place') ?? known.find((x) => x.layer === 'building') ?? known.find((x) => x.name);
  const near = hits?.find((h) => (h.distance ?? 0) < 60);
  // What is drawn under the finger is surer than what has an address near by. A sea or a wood may have no name at all.
  const hit = drawn ?? near ?? under.find((x) => x.layer !== 'boundary' && CLASS_KEYS.includes(x.class)) ?? null;
  const card = hit && /^[nwr][1-9]/.test(hit.id) ? await getFeature(dataset.id, hit.id, lang, hit.position, signal).catch((e) => none<never>(e)) : null;
  const [lon, lat] = [((((at[0] + 180) % 360) + 360) % 360) - 180, at[1]];
  const a = card?.attrs ?? {};
  const rows = [
    [w.address, card?.address ?? near?.address], [w.hours, a.opening_hours], [w.kitchen, a.cuisine?.replaceAll(';', ', ')], [w.phone, a.phone ?? a['contact:phone']], [w.site, a.website ?? a['contact:website']], [w.operator, a.operator],
    [w.area, card?.area && f.area(card.area)], [w.height, height !== null && `${num(lang, height)}\u00A0${t().units.m}`], [w.point, formatCoords([lon, lat])],
  ].flatMap(([name, value]) => (value ? [{ name: String(name), value: String(value) }] : []));
  const kind = hit && className(hit.class, lang);
  const name = card?.name || hit?.name || kind;
  return {
    title: name || w.whatNothing,
    text: [kind && kind !== name && `${kind}.`, town && town.id !== hit?.id && w.whatNear(town.name, f.distance(town.distance ?? 0))].filter(Boolean).join(' '),
    rows, note: `${w.note}${height !== null ? ', Copernicus DEM' : ''}`,
    actions: [{ label: w.go, icon: Navigation, run: () => (closeNano(), routeWith('to', [lon, lat], name || undefined)) }],
    view: () => createElement(WhatView, { d, at }),
    how: { sources: [{ name: 'OpenStreetMap' }, ...(height !== null ? [{ name: 'Copernicus DEM' }] : [])] },
  };
}

/** While this answer stands, a press on the map asks "what is it?". */
export default function WhatView({ d, at }: { d: Doing; at?: LngLat }) {
  const last = useRef(0);
  useMapClick((e) => {
    const n = ++last.current;
    void whatAt(e.lngLat, e.features, d).then((a) => n === last.current && d.answer(a), () => {});
    return true;
  });
  const w = nearDict[d.lang];
  return at ? <NearView marks={NOTHING} from={at} label={w.point} /> : null;
}
const NOTHING: never[] = [];
