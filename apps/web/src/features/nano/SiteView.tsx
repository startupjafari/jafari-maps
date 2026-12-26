import type { Overlay } from '@jafari/maps';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { siteDict } from '../../i18n/nano-site';
import { num } from '../../i18n/plural';
import { makeFormat } from '../../i18n/quantities';
import { t } from '../../i18n';
import { haversine } from '../../lib/geo';
import { useTheme } from '../../lib/settings';
import { type PinSpec, useMap, useMapClick, useOverlay, usePins } from '../../map/controller';
import { RAMPS } from '../analytics/model';
import { squareAround } from './facts';
import { KINDS } from './site-kinds';
import { type Choice, round } from './site-run';
import './site.css';

/** A cell that was pressed on the map has no number. */
type Chosen = { n: number | null; cell: number };

/** The marks of a whole town on the map, the best places, and two of them side by side. */
export default function SiteView({ choice }: { choice: Choice }) {
  const { sites, marks, spots, lang, kind } = choice;
  const w = siteDict[lang];
  const f = makeFormat(lang, t().units);
  const n = (v: number) => num(lang, v);
  const map = useMap();
  const theme = useTheme();
  const k = KINDS[kind];
  const [pair, setPair] = useState<readonly Chosen[]>(() => spots.slice(0, 2).map((s, i) => ({ n: i + 1, cell: s.cell })));

  const ramp = RAMPS[theme];
  const cells = useMemo((): Overlay | null => {
    const list = marks.score.flatMap((v, i) => (v === null ? [] : [{ id: sites.cells[i]!, color: ramp[Math.min(ramp.length - 1, Math.floor((v / 100) * ramp.length))]! }]));
    return list.length ? { type: 'hexes', cells: list.map((c) => c.id), colors: list.map((c) => c.color), color: ramp[0], opacity: 0.62, order: 10 } : null;
  }, [sites, marks, ramp]);
  useOverlay('nano-site', cells);

  const pick = useCallback((c: Chosen) => setPair((old) => (old.some((x) => x.cell === c.cell) ? old : [old[0]!, c])), []);
  const fly = (i: number) => {
    const s = spots[i]!;
    map?.fitBounds(squareAround(s.at, (k.radius * 2.6) / 1000), { padding: 40 });
    pick({ n: i + 1, cell: s.cell });
  };
  const pins = useMemo((): PinSpec[] => {
    const extra = pair.find((x) => x.n === null);
    return [
      ...spots.map((s, i): PinSpec => ({ key: `site-${i}`, position: s.at, label: w.spot(i + 1, s.name), kind: 'pin', text: String(i + 1), onClick: () => fly(i) })).reverse(),
      ...(extra ? [{ key: 'chosen', position: sites.centres[extra.cell]!, label: w.here, kind: 'dot', color: '#f59f00', active: true } satisfies PinSpec] : []),
    ];
    // `fly` is of the same things.
  }, [spots, pair, map]);
  usePins(pins);
  useMapClick((e) => {
    let best = -1;
    let least = 260;
    sites.centres.forEach((c, i) => {
      const m = haversine(c, e.lngLat);
      if (m < least) [best, least] = [i, m];
    });
    if (best < 0) return false;
    pick({ n: null, cell: best });
    return true;
  });
  // On a phone the table is under the fold: what was pressed on the map is brought into view.
  const free = pair.some((x) => x.n === null);
  useEffect(() => {
    if (free) document.querySelector('.site__two')?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }, [free, pair]);

  const mark = (cell: number) => marks.score[cell];
  const rows: [string, (cell: number) => string][] = [
    [w.mark, (c) => (mark(c) == null ? w.low : n(Math.round(mark(c)!)))],
    [w.row.people, (c) => n(round(sites.people[c]!))],
    [w.row.rivals, (c) => n(sites.counts.rivals![c]!)],
    [w.row.each, (c) => n(round(marks.each[c]!))],
    [w.row.nearest, (c) => (sites.nearest[c] == null ? w.farther(f.distance(sites.radius)) : f.distance(sites.nearest[c]!))],
    ...k.draws.map((g): [string, (cell: number) => string] => [w.draws[g][0]!.toUpperCase() + w.draws[g].slice(1), (c) => n(sites.counts[g]![c]!)]),
  ];
  const [people, room, draws] = k.weights;
  const parts = [`${w.parts.people} ${people} %`, `${w.parts.room} ${room} %`, draws > 0 && `${w.parts.draws} (${k.draws.map((g) => w.draws[g]).join(', ')}) ${draws} %`].filter(Boolean).join(', ');

  return (
    <div className="site">
      <figure className="site__legend">
        <figcaption>{w.legend}</figcaption>
        <div aria-hidden>{ramp.map((c) => <span key={c} style={{ background: c }} />)}</div>
        <p aria-hidden><span>0 · {w.less}</span><span>{w.more} · 100</span></p>
      </figure>
      <ol className="site__list">
        {spots.map((s, i) => (
          <li key={s.cell}>
            <button type="button" onClick={() => fly(i)} aria-pressed={pair.some((x) => x.cell === s.cell)}>
              <span className="site__n jm-num">{i + 1}</span>
              <span className="site__name">
                {s.name}
                <small>{w.people(n(round(sites.people[s.cell]!)), f.distance(sites.radius))} · {w.rivals(n(sites.counts.rivals![s.cell]!), k.many[lang])}</small>
              </span>
              <span className="site__mark jm-num">{n(Math.round(mark(s.cell)!))}</span>
            </button>
          </li>
        ))}
      </ol>
      {pair.length > 1 && (
        <table className="site__two">
          <caption>{w.compare}</caption>
          <thead>
            <tr>
              <td />
              {pair.map((x) => <th key={x.cell} scope="col">{x.n ? `№\u00A0${x.n}` : w.here}</th>)}
            </tr>
          </thead>
          <tbody>
            {rows.map(([name, value]) => (
              <tr key={name}>
                <th scope="row">{name}</th>
                {pair.map((x) => <td key={x.cell} className="jm-num">{value(x.cell)}</td>)}
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <p className="site__how">{w.tap} {w.how(parts)}</p>
    </div>
  );
}
