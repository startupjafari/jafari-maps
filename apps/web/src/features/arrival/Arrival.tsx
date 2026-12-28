import type { Language } from '@jafari/maps';
import { Mark, Skeleton } from '@jafari/maps-ui';
import { useEffect, useState } from 'react';
import { t } from '../../i18n';
import { arrivalDict } from '../../i18n/arrival';
import { makeFormat } from '../../i18n/quantities';
import { api, ApiError } from '../../lib/api';
import { timeOf } from '../../lib/freshness';
import { isObject } from '../../lib/storage';
import './arrival.css';

interface Arrival {
  name: string;
  metres: number | null;
  seconds: number | null;
  arrives: number | null;
  at: number | null;
  stale: boolean;
  arrived: number | null;
  expires: number;
}
const EVERY = 30_000;
const number = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
export function readArrival(v: unknown): Arrival {
  const o = isObject(v) ? v : {};
  return { name: typeof o.name === 'string' ? o.name : '', metres: number(o.metres), seconds: number(o.seconds), arrives: timeOf(o.arrives), at: timeOf(o.at), stale: o.stale === true, arrived: timeOf(o.arrived), expires: timeOf(o.expires) ?? 0 };
}
/** With its day when it is not today. */
const clock = (ms: number, lang: Language) => {
  const today = new Date().toDateString() === new Date(ms).toDateString();
  return new Intl.DateTimeFormat(lang === 'kk' ? 'ru' : lang, { hour: '2-digit', minute: '2-digit', ...(!today && { day: '2-digit', month: '2-digit' }) }).format(ms);
};

/** What a customer sees by a link: when the load comes, and nothing of who carries it or where it is. */
export function ArrivalPage({ token, lang }: { token: string; lang: Language }) {
  const w = arrivalDict[lang];
  const f = makeFormat(lang, t().units);
  const [state, setState] = useState<{ data: Arrival | null; over: boolean; trouble: boolean }>({ data: null, over: false, trouble: false });
  useEffect(() => {
    document.title = w.title;
    const ctl = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const run = async () => {
      try {
        const data = readArrival(await api<unknown>('/arrival', { method: 'POST', body: { token }, signal: ctl.signal }));
        setState({ data, over: false, trouble: false });
      } catch (e) {
        if (ctl.signal.aborted) return;
        if (e instanceof ApiError && (e.status === 404 || e.status === 400)) return setState({ data: null, over: true, trouble: false });
        setState((s) => ({ ...s, trouble: true }));
      }
      if (!ctl.signal.aborted) timer = setTimeout(() => void run(), EVERY);
    };
    void run();
    return () => (ctl.abort(), clearTimeout(timer));
  }, [token, w]);
  const { data, over, trouble } = state;
  return (
    <main className="arrival">
      <header>
        <Mark /> Jafari Maps
      </header>
      <section aria-live="polite">
        {over ? (
          <>
            <h1>{w.over}</h1>
            <p>{w.overText}</p>
          </>
        ) : !data ? (
          trouble ? null : <Skeleton />
        ) : (
          <>
            <p className="arrival__to">
              {w.to}: <strong>{data.name}</strong>
            </p>
            {data.arrived !== null ? (
              <h1>{w.arrived(clock(data.arrived, lang))}</h1>
            ) : data.at === null ? (
              <>
                <h1>{w.noData}</h1>
                <p>{w.noDataText}</p>
              </>
            ) : data.arrives === null || data.seconds === null ? (
              <h1>{w.noWay}</h1>
            ) : (
              <>
                <h1>{w.comes(clock(data.arrives, lang))}</h1>
                <p>{w.left(f.duration(data.seconds), f.distance(data.metres ?? 0))}</p>
              </>
            )}
            {data.at !== null && data.arrived === null && <p className={data.stale ? 'arrival__warn' : 'arrival__soft'}>{(data.stale ? w.stale : w.at)(clock(data.at, lang))}</p>}
          </>
        )}
        {trouble && <p className="arrival__warn">{w.trouble}</p>}
      </section>
      {data && (
        <footer>
          {data.arrived === null && w.note} {w.until(clock(data.expires, lang))}
        </footer>
      )}
    </main>
  );
}
