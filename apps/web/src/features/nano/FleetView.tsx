import type { Language, LngLat, Overlay } from '@jafari/maps';
import { Button, ConfirmDialog, toast } from '@jafari/maps-ui';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { fleetDict } from '../../i18n/nano-fleet';
import { api } from '../../lib/api';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { type PinSpec, useMapColors, useOverlay, usePins } from '../../map/controller';
import { Player } from '../command/DeviceTrack';
import { usePoll } from '../command/store';
import { getLatest, type LatestDevice, type Track } from '../command/tracks';
import { clock, type Link, titleOf } from './fleet-run';
import RoadView, { type RoadPin } from './RoadView';
import { say, voice } from './voice-speak';

/** One for each vehicle: apart from each other also for those who see no red or green. */
export const COLORS = ['#2563eb', '#e8590c', '#0f9d76', '#9333ea', '#c2255c', '#7a5c00', '#0891b2', '#475569'];
export const colorOf = (i: number) => COLORS[i % COLORS.length]!;

interface Watch {
  /** Of a zone; `null`: it is the way itself. */
  name: string | null;
  inside(p: LngLat, slack: number): boolean;
}
interface Props {
  pins: readonly RoadPin[];
  /** Devices whose marks go on moving while the answer stands. */
  live?: readonly string[];
  zones?: LngLat[][][][];
  way?: readonly LngLat[];
  /** Of each vehicle, in parts. */
  lines?: LngLat[][][];
  track?: Track;
  name?: string;
  watch?: Watch;
}

export function FleetView({ pins, live, zones, way, lines, track, name, watch }: Props) {
  return (
    <>
      <RoadView line={way} zones={zones} pins={pins} />
      {lines && <Lines lines={lines} />}
      {track && <Player track={track} name={name ?? ''} />}
      {live && <Live ids={live} watch={watch} />}
    </>
  );
}

export function Lines({ lines }: { lines: LngLat[][][] }) {
  const colors = useMapColors();
  useOverlay(
    'nano-fleet',
    useMemo((): Overlay | null => {
      const all = lines.flatMap((parts, i) => parts.filter((p) => p.length > 1).map((p) => ({ p, c: colorOf(i) })));
      return all.length ? { type: 'line', coordinates: all.map((x) => x.p), color: COLORS[0]!, colors: all.map((x) => x.c), width: 5, order: 23, outline: { color: colors.casing, width: 2 } } : null;
    }, [lines, colors]),
  );
  return null;
}

/** Where they are now, and who comes and goes. Asked again every quarter of a minute while the page is in sight. */
function Live({ ids, watch }: { ids: readonly string[]; watch?: Watch }) {
  const lang = useLang();
  const w = fleetDict[lang];
  const f = useFormat();
  const poll = usePoll('nano-fleet', getLatest);
  const devices = useMemo(() => poll.data?.devices.filter((d) => ids.includes(d.id)) ?? [], [poll.data, ids]);
  usePins(useMemo(() => devices.map((d): PinSpec => ({ key: `car-${d.id}`, position: d.position, label: `${titleOf(d)}, ${d.stale ? w.silent(clock(d.at)) : w.seen(clock(d.at))}`, kind: 'pin', text: titleOf(d).slice(0, 2), color: d.stale ? '#7a8699' : '#0f9d76' })), [devices, w]));
  const was = useRef(new Map<string, boolean>());
  const [news, setNews] = useState<{ at: number; text: string }[]>([]);
  useEffect(() => {
    if (!watch) return;
    for (const d of devices) {
      // An old place says nothing of now.
      if (d.stale) continue;
      const before = was.current.get(d.id);
      const now = watch.inside(d.position, before ? 50 : 0);
      was.current.set(d.id, now);
      if (before === undefined || before === now) continue;
      const car = titleOf(d);
      const text = watch.name === null ? (now ? w.back(car) : w.left(car, w.seen(clock(d.at)))) : now ? w.came(car, watch.name) : w.went(car, watch.name);
      setNews((n) => [{ at: d.at, text }, ...n].slice(0, 20));
      toast(text);
      if (voice.get().on) void say(text, lang);
    }
  }, [devices, watch, w, lang]);
  if (!watch) return null;
  const state = (d: LatestDevice) => (d.stale ? w.silent(clock(d.at)) : watch.inside(d.position, was.current.get(d.id) ? 50 : 0) ? (watch.name === null ? w.on : w.inside) : watch.name === null ? w.left('', '').replace(/^[:\s]+|[,\s]+$/g, '') : w.outside);
  return (
    <div className="road__watch">
      <ul role="status">
        {news.map((n, i) => (
          <li key={news.length - i}>
            <strong>{n.text}</strong> <span className="muted">{clock(n.at)}</span>
          </li>
        ))}
      </ul>
      {poll.data ? (
        <ul>
          {devices.slice(0, 12).map((d) => (
            <li key={d.id}>
              {titleOf(d)} — {state(d)}
              {d.speed !== null && !d.stale && <span className="muted">, {f.number(d.speed * 3.6)} {w.kmh}</span>}
            </li>
          ))}
        </ul>
      ) : null}
      <p className="muted small">{poll.error ? w.trouble.title : poll.data ? w.checked(clock(poll.at)) : w.waiting}</p>
    </div>
  );
}

export function LinkMade({ url, live, pins }: { url: string; live: readonly string[]; pins: readonly RoadPin[] }) {
  return (
    <>
      <FleetView live={live} pins={pins} />
      <p className="road__url">{url}</p>
    </>
  );
}

export function FleetLinks({ links, lang, until }: { links: readonly Link[]; lang: Language; until(l: Link): string }) {
  const w = fleetDict[lang];
  const t = useT();
  const [list, setList] = useState(links);
  const [ask, setAsk] = useState<Link | null>(null);
  return (
    <div className="road__watch">
      {!list.length && links.length > 0 && <p>{w.linksNone}</p>}
      <ul>
        {list.map((l) => (
          <li key={l.id} className="road__link">
            <span>{w.linkLine(l.device_name || l.device, l.name, until(l))}</span>
            <Button onClick={() => setAsk(l)}>
              {w.revoke}
            </Button>
          </li>
        ))}
      </ul>
      {ask && (
        <ConfirmDialog
          title={w.revokeTitle}
          text={w.revokeText(ask.name)}
          confirm={w.revoke}
          cancel={t.app.cancel}
          onClose={() => setAsk(null)}
          onConfirm={() => api(`/arrivals/${ask.id}`, { method: 'DELETE' }).then(() => (toast(w.revoked), setList((a) => a.filter((x) => x !== ask))), (e: unknown) => Promise.reject(new Error(explain(e).title)))}
        />
      )}
    </div>
  );
}
