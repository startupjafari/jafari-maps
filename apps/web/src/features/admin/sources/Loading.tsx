import { Button, Select, Switch, TextField, toast } from '@jafari/maps-ui';
import { CalendarPlus } from 'lucide-react';
import { useState } from 'react';
import { useLang } from '../../../i18n';
import { picturesDict } from '../../../i18n/pictures';
import { pictureDate } from '../../../i18n/satellite';
import { useFormat } from '../../../lib/format';
import { depths, patchSource, type SourceState, syncSource } from '../../../lib/sources';
import { refused } from './parts';

interface Props {
  source: SourceState;
  disabled: boolean;
  onChange(): Promise<void>;
}

/** How far ahead a model is loaded, and whether the tiers of the clouds are. */
export function ModelFields({ source: s, disabled, onChange }: Props) {
  const lang = useLang();
  const c = picturesDict[lang];
  const f = useFormat();
  const [busy, setBusy] = useState(false);
  const m = s.model;
  if (!m) return null;
  const save = async (p: { hours?: number; extra?: boolean }) => {
    setBusy(true);
    try {
      await patchSource(s.definition.id, { model: { hours: m.hours, extra: m.extra, ...p } });
      toast(c.modelSaved);
    } catch (e) {
      refused(e);
    }
    await onChange();
    setBusy(false);
  };
  const long = (h: number) => f.duration(h * 3600);
  const last = s.last_run?.cause !== 'file' && s.last_run?.state === 'done' ? s.last_run.bytes : 0;
  return (
    <>
      <div className="settings__row">
        <Select label={c.depth} value={String(m.hours)} disabled={disabled || busy} options={depths(s).map((h) => ({ value: String(h), label: c.depthTime(long(h), h === m.usual) }))} onChange={(v) => void save({ hours: Number(v) })} />
        <p className="jm-field__hint">
          {c.depthHint(long(m.usual))} {last > 0 && c.loaded(f.bytes(last))}
        </p>
      </div>
      {m.has_extra && <Switch label={c.extra} hint={c.extraHint} checked={m.extra} disabled={disabled || busy} onChange={(extra) => void save({ extra })} />}
    </>
  );
}

/** The day by UTC, as the source counts it. */
const today = () => new Date().toISOString().slice(0, 10);

/** Pictures of one day of the past, for a source that has them by days. */
export function DayField({ source: s, disabled, onChange }: Props) {
  const lang = useLang();
  const c = picturesDict[lang];
  const f = useFormat();
  const [day, setDay] = useState('');
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const since = s.definition.raster?.since ?? undefined;
  return (
    <form
      className="settings__row"
      noValidate
      onSubmit={async (e) => {
        e.preventDefault();
        if (!/^\d{4}-\d\d-\d\d$/.test(day) || day > today() || (since && day < since)) return setError(c.dayBad);
        setError(undefined);
        setBusy(true);
        try {
          await syncSource(s.definition.id, day);
          toast(c.dayStarted(pictureDate(lang, Date.parse(day), 'day')));
          setDay('');
        } catch (e) {
          refused(e);
        }
        await onChange();
        setBusy(false);
      }}
    >
      <TextField type="date" label={`${c.day}. ${c.dayLabel}`} hint={c.dayHint(f.number(s.tiles ?? 0))} error={error} value={day} min={since} max={today()} disabled={disabled || busy} onChange={(e) => (setDay(e.target.value), setError(undefined))} />
      <Button type="submit" icon={CalendarPlus} disabled={disabled || !day} loading={busy}>
        {c.dayStart}
      </Button>
    </form>
  );
}
