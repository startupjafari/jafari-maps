import type { Overlay } from '@jafari/maps';
import { Button, ConfirmDialog, Dialog, Note, Select, State, Status, Switch, TextField, toast } from '@jafari/maps-ui';
import { FileUp, KeyRound, MapPinOff, Pencil, Power, Route, ShieldCheck, Trash2, Truck } from 'lucide-react';
import { type FormEvent, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { ApiError, api } from '../../lib/api';
import { useLoad } from '../../lib/data';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { exact, relative } from '../../lib/freshness';
import { go } from '../../lib/nav';
import { canEditLayers, isAdmin, type User, useSession } from '../../lib/session';
import { reveal, useMap, useMapClick, useMapColors, useOverlay } from '../../map/controller';
import { useHoverName } from '../layers/LayersOnMap';
import { textOn } from '../layers/paint';
import { AccessDialog } from '../places/AccessDialog';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { DeviceTrack } from './DeviceTrack';
import { SignIn, Trouble } from './parts';
import { command, serverNow, useCommand, usePoll, useServerNow, useWords } from './store';
import { deleteDevice, type Device, editDevice, FILE_BYTES, getDevices, getLatest, getSettings, importTrack, type Imported, isDeviceId, type LatestDevice, REASONS, saveSettings, type TrackSettings } from './tracks';

const WEEK = 7 * 86_400_000;
/** As the server tells it. Nothing here supposes what access a new device gets. */
const onlyAdmins = (a: Device['access']) => a.role === 'admin' && !a.users;
const failed = (e: unknown) => toast(explain(e).title, { tone: 'error' });

export function Devices() {
  const w = useWords();
  const user = useSession((s) => s.user);
  const settings = useLoad(user ? `track-settings ${user.id}` : null, getSettings);
  if (!user) return <SignIn text={w.signInText.devices} />;
  if (settings.error) return <Failure error={settings.error} retry={settings.reload} />;
  if (!settings.data) return <ListSkeleton rows={4} />;
  return settings.data.enabled ? <On settings={settings.data} reload={settings.reload} /> : <Off settings={settings.data} reload={settings.reload} />;
}

/** Who will see where the devices are. Said before collecting starts and where it is set up. */
function SeenBy() {
  const c = useWords().devices;
  const admin = useSession((s) => isAdmin(s.user));
  const people = useLoad(admin ? 'track-people' : null, (s) => api<(User & { disabled: boolean })[]>('/users', { signal: s }));
  const n = people.data?.filter((u) => !u.disabled && (u.role === 'admin' || u.role === 'owner')).length;
  return (
    <div className="stack stack--tight">
      <h4>{c.seenBy}</h4>
      <p>
        {c.admins} {n ? c.adminsNow(n) : ''}
      </p>
      <p className="muted small">
        {c.change} {c.keys} {c.logged}
      </p>
    </div>
  );
}

function Off({ settings, reload }: { settings: TrackSettings; reload(): void }) {
  const c = useWords().devices;
  const t = useT();
  const admin = useSession((s) => isAdmin(s.user));
  const [ask, setAsk] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <State
        icon={MapPinOff}
        title={c.off}
        text={admin ? c.offText : `${c.offText} ${c.offAsk}`}
        action={
          admin && (
            <Button variant="primary" icon={Power} onClick={() => setAsk(true)}>
              {c.turnOn}
            </Button>
          )
        }
      />
      {ask && (
        <Dialog title={c.turnOnTitle} closeLabel={t.app.close} onClose={() => setAsk(false)}>
          <div className="stack">
            <SeenBy />
            <p>{c.keep(settings.days)}.</p>
            <Note tone="warning">{c.law}</Note>
            <div className="jm-dialog__foot">
              <Button onClick={() => setAsk(false)}>{t.app.cancel}</Button>
              <Button
                variant="primary"
                loading={busy}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await saveSettings({ enabled: true });
                    toast(c.turnedOn);
                    setAsk(false);
                    reload();
                  } catch (e) {
                    failed(e);
                    setBusy(false);
                  }
                }}
              >
                {c.turnOn}
              </Button>
            </div>
          </div>
        </Dialog>
      )}
    </>
  );
}

/** A device as the list shows it: what the server lets see of its position and, for editors, its settings. */
interface Item {
  id: string;
  name: string;
  fix: LatestDevice | null;
  device: Device | null;
}
/** The last known first. */
const merge = (latest: readonly LatestDevice[], devices: readonly Device[]): Item[] => {
  const ids = new Set([...latest, ...devices].map((d) => d.id));
  return [...ids]
    .map((id) => {
      const [fix, device] = [latest.find((d) => d.id === id) ?? null, devices.find((d) => d.id === id) ?? null];
      return { id, name: device?.name || fix?.name || '', fix, device };
    })
    .sort((a, b) => (b.fix?.at ?? 0) - (a.fix?.at ?? 0) || (a.id < b.id ? -1 : 1));
};

function On({ settings, reload }: { settings: TrackSettings; reload(): void }) {
  const w = useWords();
  const c = w.devices;
  const [editor, admin] = [useSession((s) => canEditLayers(s.user)), useSession((s) => isAdmin(s.user))];
  const opened = useCommand((s) => s.device);
  const [adding, setAdding] = useState(false);
  // Only while this section is open: every look at positions is written to the journal, and nobody should be written there for nothing.
  const latest = usePoll('latest', getLatest);
  const devices = usePoll(editor ? 'devices' : null, getDevices);
  const items = useMemo(() => merge(latest.data?.devices ?? [], devices.data ?? []), [latest.data, devices.data]);
  const item = opened === null ? undefined : items.find((d) => d.id === opened);
  // Positions are not kept on the screen once the server has refused them: access may have been taken away.
  const refused = [latest.error, devices.error].find((e) => e && [401, 403, 404, 409].includes(e.status));
  const again = () => (latest.reload(), devices.reload());
  if (refused) return <Failure error={refused} retry={() => (reload(), again())} />;
  if (!latest.data || (editor && !devices.data)) return latest.error || devices.error ? <Failure error={latest.error ?? devices.error} retry={again} /> : <ListSkeleton rows={4} />;
  if (item) return <DeviceTrack key={item.id} device={{ id: item.id, name: item.name, last: item.fix?.at ?? item.device?.last ?? null }} />;
  const closed = admin ? items.filter((d) => d.device && serverNow() - d.device.created < WEEK && onlyAdmins(d.device.access)).length : 0;
  return (
    <>
      <Trouble poll={latest.error ? latest : devices} />
      <Marks items={items} />
      {closed > 0 && (
        <div className="pad">
          <Note>{c.newOnes(closed)}</Note>
        </div>
      )}
      {!items.length && <State icon={Truck} title={c.empty} text={admin ? `${c.emptyText} ${c.how}` : c.emptyViewer} />}
      <ul aria-label={w.tabs.devices}>
        {items.map((d) => (
          <Row key={d.id} item={d} onChange={again} />
        ))}
      </ul>
      {editor && (
        <div className="section">
          <Button icon={FileUp} block onClick={() => setAdding(true)}>
            {c.import}
          </Button>
          {admin && (
            <>
              <Button icon={KeyRound} block onClick={() => go({ admin: 'keys' })}>
                {c.openKeys}
              </Button>
              <p className="muted small">{c.how}</p>
            </>
          )}
        </div>
      )}
      {admin && <Settings settings={settings} reload={reload} />}
      <p className="pad muted small">{c.logged}</p>
      {adding && <Import known={items} onClose={() => setAdding(false)} onDone={again} />}
    </>
  );
}

/** The mark stands where the device was last heard, and goes only when it is heard again: between points nobody knows. */
function Marks({ items }: { items: readonly Item[] }) {
  const w = useWords();
  const t = useT();
  const lang = useLang();
  const map = useMap();
  const colors = useMapColors();
  // Those that are in touch lie above.
  const seen = useMemo(() => items.filter((d) => d.fix).sort((a, b) => Number(a.fix!.stale === false) - Number(b.fix!.stale === false)), [items]);
  const overlay = useMemo((): Overlay | null => {
    if (!seen.length) return null;
    const color = seen.map((d) => (d.fix!.stale ? colors.track : colors.route));
    return { type: 'points', coordinates: seen.map((d) => d.fix!.position), color: colors.route, colors: color, widths: seen.map((d) => (d.fix!.stale ? 20 : 28)), icons: seen.map(() => 'truck'), textColors: color.map(textOn), order: 45, outline: { color: colors.casing, width: 2 } };
  }, [seen, colors]);
  useOverlay('command/devices', overlay);
  const find = (p: readonly [number, number]) => {
    const hit = map?.queryOverlays([p[0], p[1]], 3).find((h) => h.overlay === 'command/devices');
    return hit?.index == null ? undefined : seen[hit.index];
  };
  useMapClick((e) => {
    const d = find(e.point);
    if (d) command.set({ device: d.id });
    return !!d;
  });
  useHoverName(map, (p) => {
    const d = find(p);
    return d ? `${d.name || d.id}. ${w.devices.last(relative(d.fix!.at, t, lang, serverNow()))}` : null;
  }, () => seen.length > 0, overlay, 2);
  return null;
}

function Row({ item: d, onChange }: { item: Item; onChange(): void }) {
  const w = useWords();
  const c = w.devices;
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  const now = useServerNow();
  const admin = useSession((s) => isAdmin(s.user));
  const [dialog, setDialog] = useState<'name' | 'access' | 'delete' | null>(null);
  const [name, setName] = useState(d.name);
  const [busy, setBusy] = useState(false);
  const title = d.name || d.id;
  const at = d.fix?.at ?? d.device?.last ?? null;
  const access = d.device?.access;
  const people = access && (access.users ? t.layers.access.listed(access.users.length) : t.layers.access.role[access.role]);
  const close = () => setDialog(null);
  const rename = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await editDevice(d.id, { name: name.trim() || null });
      toast(c.renamed);
      close();
      onChange();
    } catch (err) {
      failed(err);
    } finally {
      setBusy(false);
    }
  };
  return (
    <li className="section command__device" data-stale={d.fix?.stale || undefined}>
      <h3>
        <Truck size={20} aria-hidden />
        <span>
          {title}
          {d.name && <span className="muted small cap">{d.id}</span>}
        </span>
      </h3>
      {at === null ? (
        <p className="small">{c.noPoints}</p>
      ) : (
        <p className="command__meta">
          {d.fix && <Status tone={d.fix.stale ? 'neutral' : 'success'}>{d.fix.stale ? c.stale : c.live}</Status>}
          <span title={exact(at, lang)}>{c.last(relative(at, t, lang, now))}</span>
          {d.fix && !d.fix.stale && d.fix.speed !== null && <span className="jm-num">{`${f.number(d.fix.speed * 3.6)}\u00A0${w.track.kmh}`}</span>}
        </p>
      )}
      {people && <p className="small">{c.visible(people)}</p>}
      <div className="tiles">
        <Button icon={Route} disabled={at === null} aria-label={`${w.track.title}: ${title}`} onClick={() => (d.fix && reveal(d.fix.position), command.set({ device: d.id }))}>
          {w.track.title}
        </Button>
        {d.device && (
          <>
            {admin && (
              <Button variant={onlyAdmins(d.device.access) ? 'primary' : 'secondary'} icon={ShieldCheck} aria-label={`${onlyAdmins(d.device.access) ? c.give : c.access}: ${title}`} onClick={() => setDialog('access')}>
                {onlyAdmins(d.device.access) ? c.give : c.access}
              </Button>
            )}
            <Button icon={Pencil} aria-label={`${c.name}: ${title}`} onClick={() => (setName(d.name), setDialog('name'))}>
              {c.name}
            </Button>
            <Button variant="danger" icon={Trash2} aria-label={`${t.app.delete}: ${title}`} onClick={() => setDialog('delete')}>
              {t.app.delete}
            </Button>
          </>
        )}
      </div>
      {dialog === 'access' && d.device && <AccessDialog name={title} access={d.device.access} words={c.words} save={(access) => editDevice(d.id, { access: access ?? undefined }).then(onChange)} onClose={close} />}
      {dialog === 'name' && (
        <Dialog title={`${c.name}: ${d.id}`} closeLabel={t.app.close} onClose={close}>
          <form className="stack" onSubmit={rename}>
            <TextField label={c.name} hint={c.nameHint} value={name} maxLength={120} autoFocus onChange={(e) => setName(e.target.value)} />
            <div className="jm-dialog__foot">
              <Button onClick={close}>{t.app.cancel}</Button>
              <Button variant="primary" type="submit" loading={busy}>
                {t.app.save}
              </Button>
            </div>
          </form>
        </Dialog>
      )}
      {dialog === 'delete' && (
        <ConfirmDialog
          title={c.deleteTitle}
          text={c.deleteText(title)}
          confirm={c.deleteDo}
          cancel={t.app.cancel}
          onClose={close}
          onConfirm={() => deleteDevice(d.id).then(() => (toast(c.deleted), onChange()), (e: unknown) => Promise.reject(new Error(explain(e).title)))}
        />
      )}
    </li>
  );
}

function Settings({ settings, reload }: { settings: TrackSettings; reload(): void }) {
  const c = useWords().devices;
  const t = useT();
  const [days, setDays] = useState(String(settings.days));
  const [ask, setAsk] = useState<'off' | 'shorter' | null>(null);
  const n = Number(days);
  const good = Number.isInteger(n) && n >= 1 && n <= settings.most;
  const save = (body: { enabled?: boolean; days?: number }, said: string) => saveSettings(body).then(() => (toast(said), reload()));
  return (
    <div className="section">
      <h3>{c.settings}</h3>
      <Switch label={c.turnOff} checked onChange={() => setAsk('off')} />
      <form
        className="stack stack--tight"
        onSubmit={(e) => {
          e.preventDefault();
          if (n < settings.days) setAsk('shorter');
          else save({ days: n }, c.saved).catch(failed);
        }}
      >
        <TextField label={c.days} hint={c.daysHint(settings.most)} error={good ? undefined : c.daysHint(settings.most)} type="number" inputMode="numeric" min={1} max={settings.most} step={1} value={days} onChange={(e) => setDays(e.target.value)} />
        <Button type="submit" disabled={!good || n === settings.days}>
          {t.app.save}
        </Button>
      </form>
      <SeenBy />
      <p className="muted small">{c.law}</p>
      {ask === 'off' && <ConfirmDialog title={c.turnOffTitle} text={c.turnOffText} confirm={c.turnOffDo} cancel={t.app.cancel} safe onClose={() => setAsk(null)} onConfirm={() => save({ enabled: false }, c.turnedOff).catch((e: unknown) => Promise.reject(new Error(explain(e).title)))} />}
      {ask === 'shorter' && <ConfirmDialog title={c.shorterTitle} text={c.shorterText(n)} confirm={c.shorterDo} cancel={t.app.cancel} onClose={() => setAsk(null)} onConfirm={() => save({ days: n }, c.saved).catch((e: unknown) => Promise.reject(new Error(explain(e).title)))} />}
    </div>
  );
}

function Import({ known, onClose, onDone }: { known: readonly Item[]; onClose(): void; onDone(): void }) {
  const c = useWords().devices;
  const t = useT();
  const f = useFormat();
  const input = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const [device, setDevice] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<Imported | null>(null);
  const id = device.trim();
  // Of what the server lists after the file has come: a device closed to its loader is not there.
  const mine = known.find((d) => d.id === id);
  const admin = useSession((s) => isAdmin(s.user));
  const format = /\.gpx$/i.test(file?.name ?? '') ? 'gpx' : /\.csv$/i.test(file?.name ?? '') ? 'csv' : null;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!file || !format) return setError(c.noFile);
    if (file.size > FILE_BYTES) return setError(c.tooBig);
    if (!admin && !id) return setError(c.needDevice);
    if (!isDeviceId(id)) return setError(c.badDevice);
    setBusy(true);
    try {
      setDone(await importTrack(id, format, file));
      onDone();
    } catch (err) {
      const words: Record<string, string> = { invalid_file: c.badFile, too_large: c.tooBig, no_space: c.noSpace, disabled: c.disabled, not_found: c.notOpen };
      setError((err instanceof ApiError && words[err.code]) || explain(err).title);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog title={c.importTitle} closeLabel={t.app.close} onClose={onClose}>
      {done ? (
        <div className="stack" role="status">
          <p>{done.accepted ? c.accepted(done.accepted) : c.nothing}</p>
          {REASONS.some((r) => done.rejected[r]) && (
            <>
              <h4>{c.rejected}</h4>
              <ul className="command__reasons">
                {REASONS.filter((r) => done.rejected[r]).map((r) => (
                  <li key={r}>
                    {c.reasons[r]}: <span className="jm-num">{f.number(done.rejected[r])}</span>
                  </li>
                ))}
              </ul>
            </>
          )}
          <div className="jm-dialog__foot">
            <Button onClick={onClose}>{t.app.close}</Button>
            {done.accepted > 0 && mine && (
              <Button variant="primary" onClick={() => (command.set({ device: id }), onClose())}>
                {c.open}
              </Button>
            )}
          </div>
        </div>
      ) : !admin && !known.length ? (
        <p>{c.noneOpen}</p>
      ) : (
        <form className="stack" onSubmit={submit}>
          <div className="stack stack--tight">
            <span className="jm-field__label">{c.file}</span>
            <Button icon={FileUp} onClick={() => input.current?.click()}>
              {file ? file.name : c.choose}
            </Button>
            <input ref={input} type="file" hidden accept=".gpx,.csv,application/gpx+xml,text/csv" aria-label={c.file} onChange={(e) => (setFile(e.target.files?.[0] ?? null), setError(null))} />
            <p className="muted small">{c.fileHint}</p>
          </div>
          {admin ? (
            <>
              <TextField label={c.device} hint={c.deviceHint} value={device} required maxLength={64} autoCapitalize="none" autoComplete="off" spellCheck={false} list="command-devices" onChange={(e) => (setDevice(e.target.value), setError(null))} />
              <datalist id="command-devices">
                {known.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </datalist>
              {isDeviceId(id) && (known.some((d) => d.id === id) ? <p className="muted small">{c.isKnown}</p> : <Note>{c.isNew}</Note>)}
            </>
          ) : (
            <>
              <Select label={c.device} value={device} options={known.map((d) => ({ value: d.id, label: d.name ? `${d.name} (${d.id})` : d.id }))} onChange={(v) => (setDevice(v), setError(null))} />
              <p className="muted small">{c.onlyOpen}</p>
            </>
          )}
          {error && (
            <p className="jm-field__error" role="alert">
              {error}
            </p>
          )}
          <div className="jm-dialog__foot">
            <Button onClick={onClose}>{t.app.cancel}</Button>
            <Button variant="primary" type="submit" loading={busy}>
              {c.upload}
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
