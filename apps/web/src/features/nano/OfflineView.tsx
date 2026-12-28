import type { LngLat } from '@jafari/maps';
import { Button, IconButton, toast } from '@jafari/maps-ui';
import { Download, Trash2, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLang } from '../../i18n';
import { selfDict } from '../../i18n/nano-self';
import { isAbort } from '../../lib/api';
import { useDataset } from '../../lib/data';
import { useFormat } from '../../lib/format';
import { useOnline } from '../../lib/media';
import { date } from '../../i18n/plural';
import { mapState } from '../../map/controller';
import { type Area, boxOf, check, download, dropArea, nameOfArea, REACHES, shellSize, urlsOf, useOffline, weigh } from './self-offline';
import './self.css';

/** Which area to take, how much it weighs, and what is here already. */
export default function OfflineView() {
  const lang = useLang();
  const d = selfDict[lang];
  const f = useFormat();
  const dataset = useDataset();
  const online = useOnline();
  const { areas, shell, done } = useOffline((s) => s);
  const [reach, setReach] = useState<(typeof REACHES)[number]>(15);
  const [relief, setRelief] = useState(true);
  const [centre, setCentre] = useState<LngLat | null>(null);
  const [name, setName] = useState('');
  const [size, setSize] = useState<number | 'error' | null>(null);
  const job = useRef<AbortController | null>(null);
  useEffect(() => {
    void check();
    const { map } = mapState.get();
    if (!map) return;
    const look = () => {
      const [lon, lat] = map.camera().center;
      setCentre([+lon.toFixed(4), +lat.toFixed(4)]);
    };
    look();
    // The answer may have come while the map is still flying.
    const timer = setInterval(look, 1500);
    return () => clearInterval(timer);
  }, []);
  const key = centre && `${centre} ${reach} ${relief}`;
  useEffect(() => {
    if (!centre || !dataset || !online || done !== null) return;
    setSize(null);
    const ctl = new AbortController();
    const timer = setTimeout(() => {
      Promise.all([nameOfArea(centre, lang, ctl.signal), weigh(urlsOf(dataset, boxOf(centre, reach), relief), ctl.signal), shell || shellSize(ctl.signal)]).then(
        ([n, tiles, program]) => {
          if (ctl.signal.aborted) return;
          setName(n);
          setSize(tiles + (shell ? 0 : program));
        },
        (e: unknown) => !isAbort(e) && !ctl.signal.aborted && setSize('error'),
      );
    }, 400);
    return () => (clearTimeout(timer), ctl.abort());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, dataset, online, done === null, lang]);
  const take = async () => {
    if (!centre || !dataset) return;
    const ctl = (job.current = new AbortController());
    try {
      await download({ name, centre, reach, relief: relief && !!dataset.terrain }, dataset, ctl.signal);
      toast(d.offlineDone(name));
    } catch (e) {
      if (!ctl.signal.aborted) toast(e instanceof DOMException && e.name === 'QuotaExceededError' ? d.offlineFull : d.offlineFailed, { tone: 'error' });
    }
  };
  const old = (a: Area) => !!dataset && a.version !== dataset.version;
  return (
    <div className="offline">
      {areas.length > 0 && (
        <ul aria-label={d.offlineHave}>
          {areas.map((a) => (
            <li key={a.id}>
              <div>
                <strong>{a.name}</strong>
                <span>
                  {d.offlineBox(a.reach * 2)} · {f.bytes(a.bytes)} · {date(lang, a.at)}
                </span>
                {old(a) && online && <span>{d.offlineOld}</span>}
              </div>
              <IconButton label={d.offlineDelete(a.name)} icon={Trash2} onClick={() => void dropArea(a.id).then(() => toast(d.offlineDeleted(a.name)))} />
            </li>
          ))}
        </ul>
      )}
      {shell > 0 && <p>{d.offlineShell(f.bytes(shell))}</p>}
      {done !== null ? (
        <>
          <progress value={done} max={1} aria-label={d.offlineRuns} />
          <p>{d.offlineRuns} {Math.round(done * 100)}%</p>
          <Button variant="secondary" icon={X} onClick={() => job.current?.abort()}>
            {d.commandCancel}
          </Button>
        </>
      ) : online ? (
        <>
          <fieldset>
            <legend>{d.offlineAround(name || '…')}</legend>
            <div className="offline__do">
              {REACHES.map((r) => (
                <Button key={r} variant={r === reach ? 'primary' : 'secondary'} aria-pressed={r === reach} onClick={() => setReach(r)}>
                  {d.offlineBox(r * 2)}
                </Button>
              ))}
            </div>
          </fieldset>
          <div className="offline__do offline__take">
            <Button variant="primary" icon={Download} disabled={typeof size !== 'number'} onClick={() => void take()}>
              {d.offlineTake}
            </Button>
            <p aria-live="polite">{size === 'error' ? d.offlineFailed : size === null ? d.offlineWeighs : d.offlineSize(f.bytes(size), !shell)}</p>
          </div>
          {dataset?.terrain && (
            <label className="offline__check">
              <input type="checkbox" checked={relief} onChange={(e) => setRelief(e.target.checked)} />
              {d.offlineRelief}
            </label>
          )}
        </>
      ) : (
        <p>{d.offlineNow}</p>
      )}
    </div>
  );
}
