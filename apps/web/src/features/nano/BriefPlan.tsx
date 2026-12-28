import { Button, Select, Switch, toast } from '@jafari/maps-ui';
import { CalendarClock } from 'lucide-react';
import { lazy, Suspense, useEffect, useState } from 'react';
import { useLang } from '../../i18n';
import { briefDict } from '../../i18n/nano-brief';
import { useSession } from '../../lib/session';
import { useStore } from '../../lib/store';
import { layers } from '../places/layers';
import { openBrief } from './brief';
import { clock, getBriefs, getPlan, keep, kept, type Plan, setPlan, stopPlan } from './brief-data';
import MineOnMap, { type Marked } from './MineOnMap';
import './watch.css';

const MailAddress = lazy(() => import('../auth/MailAddress'));

const HOURS = Array.from({ length: 24 }, (_, h) => ({ value: String(h), label: `${String(h).padStart(2, '0')}:00` }));

/** Under a brief: how it was made, and whether there is one every day. */
export default function BriefPlan({ marked, more }: { marked: Marked; more: string }) {
  const lang = useLang();
  const d = briefDict[lang];
  const user = useSession((s) => s.user);
  return (
    <>
      <MineOnMap marked={marked} more={more} />
      <section className="brief" aria-label={d.every}>
        <h3>
          <CalendarClock size={18} aria-hidden />
          {d.every}
        </h3>
        {user ? <OnServer /> : <Here />}
      </section>
    </>
  );
}

export function Here() {
  const d = briefDict[useLang()];
  const on = useStore(kept, (s) => s.on);
  return (
    <>
      <p>{on ? d.guestOn : d.guestOff}</p>
      <Button onClick={() => keep({ on: !on })}>{on ? d.guestTurnOff : d.guestTurnOn}</Button>
    </>
  );
}

export function OnServer() {
  const lang = useLang();
  const d = briefDict[lang];
  /** `undefined`: not known yet. */
  const [plan, set] = useState<Plan | null | undefined>();
  const [hour, setHour] = useState('7');
  const [days, setDays] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const ctl = new AbortController();
    getPlan(ctl.signal).then((p) => {
      set(p);
      if (p) setHour(String(p.hour));
    }, () => undefined);
    getBriefs(ctl.signal).then(setDays, () => undefined);
    return () => ctl.abort();
  }, []);
  const act = async (f: () => Promise<Plan | null>) => {
    setBusy(true);
    try {
      set(await f());
    } catch {
      toast(d.failed, { tone: 'error' });
    }
    setBusy(false);
  };
  const save = (h: string, mail = plan?.mail ?? false) => act(() => setPlan({ hour: Number(h), ...clock(), places: true, layers: (layers.get().items ?? []).slice(0, 50).map((l) => l.id), mail, lang }));
  const stop = () =>
    act(async () => {
      await stopPlan();
      setDays([]);
      toast(d.stopped);
      return null;
    });
  if (plan === undefined) return null;
  return (
    <>
      <p>{plan ? d.serverOn(HOURS[plan.hour]!.label, plan.zone) : d.serverOff}</p>
      <div className="brief__do">
        <Select
          label={d.hour}
          value={hour}
          options={HOURS}
          disabled={busy}
          onChange={(h) => {
            setHour(h);
            if (plan) void save(h);
          }}
        />
        {plan ? <Button disabled={busy} onClick={() => void stop()}>{d.turnOff}</Button> : <Button disabled={busy} onClick={() => void save(hour)}>{d.turnOn}</Button>}
      </div>
      {plan && <Switch label={d.mail} hint={d.mailHint} checked={plan.mail} disabled={busy} onChange={(on) => void save(hour, on)} />}
      {plan?.mail && <Suspense><MailAddress /></Suspense>}
      {days.length > 0 && (
        <>
          <p>{d.older}</p>
          <div className="brief__days">
            {days.slice(0, 7).map((x) => (
              <Button key={x} variant="ghost" onClick={() => void openBrief(x, lang).catch(() => toast(d.failed, { tone: 'error' }))}>
                {x.slice(8)}.{x.slice(5, 7)}
              </Button>
            ))}
          </div>
        </>
      )}
    </>
  );
}
