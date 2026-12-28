import { Button, Dialog, Note, Select, Skeleton, Switch, TextField } from '@jafari/maps-ui';
import { useEffect, useRef, useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { isAbort } from '../../../lib/api';
import { datasets } from '../../../lib/data';
import { useFormat } from '../../../lib/format';
import {
  addSource, type Definition, duration, type Field, formatOf, FORMATS, goodAddress, guess, hasFields, idFrom, intervals, type Mapping, needsMapping, patchSource, propsFrom,
  readArea, seconds, type SourceFormat, type SourceKind, type SourceState, testSource, type TestReport, timeFormat,
} from '../../../lib/sources';
import { useStore } from '../../../lib/store';
import { datasetName } from '../../DatasetFacts';
import { ToggleTile } from '../../ToggleTile';
import { AudienceField, cleanNames, EMPTY_LICENSE, LicenseFields, LookFields, NameFields, TextArea } from './fields';
import { FormError, refused, sentence } from './parts';
import { Report } from './Report';

const STEPS = ['address', 'check', 'about'] as const;
type Step = (typeof STEPS)[number];

const WORLD: Definition['bbox'] = [-180, -90, 180, 90];
const fresh = (): Definition => ({
  id: '',
  names: {},
  readiness: 'ready',
  license: EMPTY_LICENSE,
  group: 'live',
  theme: '',
  color: '#6ca8ff',
  icon: 'map-pin',
  shape: 'point',
  kind: 'observation',
  request: { format: 'json', urls: [] },
  schedule: { every: '1h', fresh_for: '3h', at_least: '1m' },
  bbox: WORLD,
  mapping: {},
  internal: false,
});

/** What the server gets: without the empty places a form always has. */
export function finish(d: Definition): Definition {
  const mapping = Object.fromEntries(Object.entries(d.mapping ?? {}).filter(([, v]) => v !== null && v !== '' && v !== undefined));
  return { ...d, names: cleanNames(d.names), theme: d.theme || d.id, mapping };
}
const shapeOf = (r: TestReport | null): Definition['shape'] | null => {
  const type = r?.sample[0]?.geometry.type;
  return !type ? null : /Polygon/.test(type) ? 'area' : /Line/.test(type) ? 'line' : 'point';
};

interface Props {
  /** A source to change; without it a new one is made. */
  initial?: Definition;
  taken: readonly string[];
  onClose(): void;
  onDone(s: SourceState): void;
}

export function SourceForm({ initial, taken, onClose, onDone }: Props) {
  const t = useT();
  const d = t.admin.sources;
  const [step, setStep] = useState<Step>('address');
  const [def, setDef] = useState<Definition>(() => initial ?? fresh());
  const [urls, setUrls] = useState(def.request?.urls.join('\n') ?? '');
  /** The format follows the address until the person has chosen one. */
  const [chosen, setChosen] = useState(!!initial);
  const [area, setArea] = useState(def.bbox.join(', '));
  const [enable, setEnable] = useState(true);
  const [open, setOpen] = useState(false);
  const [report, setReport] = useState<TestReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [wrong, setWrong] = useState<string | null>(null);
  const ctl = useRef<AbortController | null>(null);
  useEffect(() => () => ctl.current?.abort(), []);

  const request = def.request!;
  const format = request.format;
  const keyed = def.readiness === 'needs_key';
  const set = (p: Partial<Definition>) => setDef((x) => ({ ...x, ...p }));
  const ask = (p: Partial<NonNullable<Definition['request']>>) => set({ request: { ...request, ...p } });

  const check = async (next: Definition) => {
    ctl.current?.abort();
    const mine = (ctl.current = new AbortController());
    setDef(next);
    setChecking(true);
    setError(null);
    try {
      let r = await testSource({ definition: finish(next) }, mine.signal);
      const blank = !Object.values(next.mapping ?? {}).some((v) => (Array.isArray(v) ? v.length : typeof v === 'object' && v ? Object.keys(v).length : v));
      if (blank && r.fields?.length && hasFields(next.request!.format)) {
        // The first look at a new answer: what can be recognized is filled in and tried at once.
        const mapping = proposal(r.fields, r.records, next.request!.format);
        const better = { ...next, mapping };
        setDef(better);
        if (Object.keys(mapping).length) {
          const second = await testSource({ definition: finish(better) }, mine.signal);
          r = { ...second, fields: second.fields?.length ? second.fields : r.fields, records: second.records?.length ? second.records : r.records };
        }
      }
      if (!mine.signal.aborted) setReport(r);
    } catch (e) {
      if (mine.signal.aborted || isAbort(e)) return;
      setReport(null);
      setError(sentence(e));
    }
    if (!mine.signal.aborted) setChecking(false);
  };

  const submit = async () => {
    setError(null);
    if (step === 'address') {
      const list = urls.split('\n').map((x) => x.trim()).filter(Boolean);
      if (!list.length || !list.every((x) => goodAddress(x, !!def.internal))) return setWrong(def.internal ? d.badInternal : d.badAddress);
      setWrong(null);
      const next = {
        ...def,
        id: initial?.id ?? idFrom(list[0]!, taken),
        request: { ...request, urls: list },
        ...(format === 'wms' ? { shape: 'raster' as const } : { raster: null }),
      };
      setStep('check');
      setReport(null);
      if (keyed && !initial) setDef(next);
      else await check(next);
      return;
    }
    if (step === 'check') return setStep('about');
    const bbox = readArea(area);
    if (!bbox) return setError(d.badArea);
    const made = finish({ ...def, bbox, shape: format === 'wms' ? 'raster' : (shapeOf(report) ?? def.shape) });
    if (!made.license.store) return setError(d.mustStore);
    setBusy(true);
    try {
      let s = initial ? await patchSource(initial.id, { definition: made }) : await addSource(made);
      const more = { ...(open && { access: null }), ...(enable && !keyed && !s.enabled && { enabled: true }) };
      // It is there already: if this fails, it stays closed and still, and its page tells so.
      if (!initial && Object.keys(more).length) s = await patchSource(s.definition.id, more).catch((x) => (refused(x), s));
      onDone(s);
    } catch (e) {
      setError(sentence(e));
      setBusy(false);
    }
  };

  const ready = step !== 'check' || (!checking && (!!report?.ok || keyed));
  return (
    <Dialog title={initial ? d.editSource : d.byAddress} closeLabel={t.app.close} onClose={onClose}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <p className="muted small" aria-live="polite">
          {d.step(STEPS.indexOf(step) + 1, STEPS.length, d.steps[step])}
        </p>
        {step === 'address' && (
          <>
            <TextArea
              label={d.address}
              hint={d.addressHint}
              error={wrong}
              value={urls}
              required
              placeholder="https://"
              onChange={(v) => {
                setUrls(v);
                setWrong(null);
                const guessed = formatOf(v.split('\n')[0]!);
                if (!chosen && guessed) ask({ format: guessed });
              }}
            />
            <Select<SourceFormat>
              label={d.format}
              value={format}
              options={FORMATS.map((f) => ({ value: f, label: d.formats[f] }))}
              onChange={(f) => {
                setChosen(true);
                set({ request: { ...request, format: f }, mapping: {} });
              }}
            />
            {format === 'wms' && <RasterFields def={def} onChange={set} />}
            <Switch label={d.internal} hint={d.internalHint} checked={!!def.internal} onChange={(internal) => set({ internal })} />
            <Switch label={d.wantsKey} hint={d.wantsKeyHint} checked={keyed} onChange={(on) => set({ readiness: on ? 'needs_key' : 'ready' })} />
            {keyed && <TextField label={d.keyHeader} hint={d.keyHeaderHint} value={request.key_header ?? ''} pattern="[A-Za-z0-9\-]+" maxLength={64} onChange={(e) => ask({ key_header: e.target.value || null })} />}
          </>
        )}
        {step === 'check' && (
          <>
            {checking ? (
              <div className="stack" role="status" aria-label={d.checking}>
                <p className="muted">{d.checking}</p>
                <Skeleton height={44} />
                <Skeleton height={44} />
              </div>
            ) : report ? (
              <div role="status">
                <Report report={report} tiles={format === 'wms'} />
              </div>
            ) : (
              keyed && <Note>{d.keyLater}</Note>
            )}
            {!checking && (report || keyed) && hasFields(format) && (
              <MappingFields format={format} mapping={def.mapping ?? {}} report={report} onChange={(mapping) => set({ mapping })} onRecords={(records) => void check({ ...def, mapping: { records } })} />
            )}
            {!checking && (
              <Button block onClick={() => void check(def)}>
                {d.again}
              </Button>
            )}
          </>
        )}
        {step === 'about' && <About def={def} onChange={set} area={area} onArea={setArea} />}
        {step === 'about' && !initial && <AudienceField open={open} onChange={setOpen} />}
        {step === 'about' && !initial && (keyed ? <Note>{d.keyAfter}</Note> : <Switch label={d.enableNow} checked={enable} onChange={setEnable} />)}
        <FormError>{error}</FormError>
        <div className="jm-dialog__foot">
          <Button onClick={step === 'address' ? onClose : () => (ctl.current?.abort(), setChecking(false), setError(null), setStep(STEPS[STEPS.indexOf(step) - 1]!))}>{step === 'address' ? t.app.cancel : t.app.back}</Button>
          <Button variant="primary" type="submit" loading={busy} disabled={!ready}>
            {step !== 'about' ? d.nextStep : initial ? t.app.save : d.add}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function proposal(fields: readonly Field[], records: readonly string[] | undefined, format: SourceFormat): Mapping {
  const g = guess(fields);
  const own = needsMapping(format);
  const m: Mapping = {};
  if (own && records?.[0]) m.records = records[0];
  if (g.id) m.id = g.id;
  if (own && g.lon && g.lat) Object.assign(m, { lon: g.lon, lat: g.lat });
  else if (own && g.geometry) m.geometry = g.geometry;
  if (g.name) m.name = { ru: g.name };
  if (g.observed) Object.assign(m, { observed: [g.observed], observed_format: timeFormat(fields.find((f) => f.path === g.observed)!.sample) });
  return m;
}

function RasterFields({ def, onChange }: { def: Definition; onChange(p: Partial<Definition>): void }) {
  const d = useT().admin.sources;
  const r = def.raster ?? { layer: '', min_zoom: 3, max_zoom: 6 };
  const zoom = (v: string) => Math.min(12, Math.max(0, Math.trunc(Number(v)) || 0));
  // The value goes to the source as soon as the fields are seen, so that untouched defaults are sent too.
  useEffect(() => {
    if (!def.raster) onChange({ raster: r });
  }, []);
  return (
    <>
      <TextField label={d.wmsLayer} hint={d.wmsLayerHint} value={r.layer} required maxLength={200} onChange={(e) => onChange({ raster: { ...r, layer: e.target.value } })} />
      <div className="pair">
        <TextField label={d.zoomFrom} type="number" inputMode="numeric" min={0} max={r.max_zoom} value={r.min_zoom} onChange={(e) => onChange({ raster: { ...r, min_zoom: zoom(e.target.value) } })} />
        <TextField label={d.zoomTo} type="number" inputMode="numeric" min={r.min_zoom} max={12} value={r.max_zoom} onChange={(e) => onChange({ raster: { ...r, max_zoom: zoom(e.target.value) } })} />
      </div>
      <p className="jm-field__hint">{d.wmsHint}</p>
    </>
  );
}

const TIMES = ['rfc3339', 'unix', 'unix_ms'] as const;

interface MappingProps {
  format: SourceFormat;
  mapping: Mapping;
  report: TestReport | null;
  onChange(m: Mapping): void;
  onRecords(path: string): void;
}
function MappingFields({ format, mapping: m, report, onChange, onRecords }: MappingProps) {
  const t = useT();
  const d = t.admin.sources;
  const fields = report?.fields ?? [];
  const own = needsMapping(format);
  const set = (p: Partial<Mapping>) => onChange({ ...m, ...p });
  /** A choice from the answer; without an answer the path is typed. */
  const path = (label: string, value: string | null | undefined, put: (v: string | null) => void) => {
    if (!fields.length) return <TextField label={label} value={value ?? ''} placeholder="a.b.c" maxLength={200} onChange={(e) => put(e.target.value.trim() || null)} />;
    const known = value && !fields.some((f) => f.path === value) ? [{ path: value, sample: '' }] : [];
    return (
      <Select
        label={label}
        value={value ?? ''}
        onChange={(v) => put(v || null)}
        options={[{ value: '', label: d.notUsed }, ...[...known, ...fields].map((f) => ({ value: f.path, label: f.sample ? `${f.path}: ${f.sample}` : f.path }))]}
      />
    );
  };
  const observed = m.observed?.[0];
  const time = m.observed_format ?? 'rfc3339';
  const props = m.props ?? [];
  const used = new Set([m.lon, m.lat, m.geometry, m.name?.ru, m.name?.kk, m.name?.en, observed]);
  const more = fields.filter((f) => !used.has(f.path) || props.some((p) => p.path === f.path));
  return (
    <div className="stack" role="group" aria-label={d.mapping}>
      <div>
        <h3 className="jm-field__label">{d.mapping}</h3>
        <p className="jm-field__hint">{fields.length ? d.mappingHint : d.mappingBlind}</p>
      </div>
      {own &&
        format !== 'csv' &&
        (report?.records && report.records.length > 1 ? (
          <Select label={d.records} value={m.records ?? report.records[0]!} options={report.records.map((r) => ({ value: r, label: r || d.root }))} onChange={onRecords} />
        ) : (
          !fields.length && <TextField label={d.records} value={m.records ?? ''} maxLength={200} onChange={(e) => set({ records: e.target.value.trim() || null })} />
        ))}
      {own && !m.geometry && (
        <div className="pair">
          {path(d.lat, m.lat, (lat) => set({ lat }))}
          {path(d.lon, m.lon, (lon) => set({ lon }))}
        </div>
      )}
      {own && !m.lat && !m.lon && path(d.geometry, m.geometry, (geometry) => set({ geometry }))}
      {own && !m.lat && !m.lon && !m.geometry && path(d.addressField, m.address?.[0], (a) => set({ address: a ? [a] : [] }))}
      {path(d.nameField, m.name?.ru ?? m.name?.kk ?? m.name?.en, (v) => set({ name: v ? { ru: v } : {} }))}
      {path(d.idField, m.id, (id) => set({ id }))}
      {path(d.observedField, observed, (v) => set({ observed: v ? [v] : [], observed_format: v ? timeFormat(fields.find((f) => f.path === v)?.sample ?? '') : null }))}
      {observed && (
        <>
          <Select
            label={d.timeFormat}
            value={(TIMES as readonly string[]).includes(time) ? time : 'own'}
            onChange={(v) => set({ observed_format: v === 'own' ? '%d.%m.%Y %H:%M' : v })}
            options={[...TIMES.map((x) => ({ value: x as string, label: d.times[x] })), { value: 'own', label: d.times.own }]}
          />
          {!(TIMES as readonly string[]).includes(time) && <TextField label={d.pattern} hint={d.patternHint} value={time} required maxLength={64} onChange={(e) => set({ observed_format: e.target.value })} />}
        </>
      )}
      {more.length > 0 && (
        <div className="stack stack--tight">
          <span className="jm-field__label" id="src-props">
            {d.props}
          </span>
          <div className="tiles tiles--scroll" role="group" aria-labelledby="src-props">
            {more.map((f) => {
              const on = props.some((p) => p.path === f.path);
              const paths = props.map((p) => p.path);
              return <ToggleTile key={f.path} label={f.path} hint={f.sample || undefined} checked={on} onChange={() => set({ props: propsFrom(on ? paths.filter((x) => x !== f.path) : [...paths, f.path], props) })} />;
            })}
          </div>
        </div>
      )}
    </div>
  );
}

const KINDS: readonly SourceKind[] = ['observation', 'forecast', 'reference'];

function About({ def, onChange, area, onArea }: { def: Definition; onChange(p: Partial<Definition>): void; area: string; onArea(v: string): void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const maps = useStore(datasets, (s) => s.list) ?? [];
  const every = seconds(def.schedule.every) ?? 3600;
  const freshFor = seconds(def.schedule.fresh_for) ?? every * 3;
  const areas = [{ value: WORLD.join(', '), label: d.world }, ...maps.map((m) => ({ value: m.bbox.map((x) => +x.toFixed(4)).join(', '), label: datasetName(m, lang) }))].filter((a, i, all) => all.findIndex((b) => b.value === a.value) === i);
  const listed = areas.some((a) => a.value === area);
  const times = intervals('1m', every).map((x) => ({ value: String(x), label: d.everyTime(f.duration(x)) }));
  const themes = Object.entries(d.themes).map(([value, label]) => ({ value, label }));
  const theme = def.theme && def.theme in d.themes ? def.theme : '';
  return (
    <>
      <NameFields value={def.names} onChange={(names) => onChange({ names })} />
      <LicenseFields value={def.license} onChange={(license) => onChange({ license })} />
      <Select<SourceKind> label={d.kindTitle} value={def.kind} onChange={(kind) => onChange({ kind })} options={KINDS.map((k) => ({ value: k, label: d.kind[k] }))} />
      <Select
        label={d.every}
        value={String(every)}
        options={times}
        // Data that is asked for rarely must not look outdated between two requests.
        onChange={(v) => onChange({ schedule: { ...def.schedule, every: duration(Number(v)), fresh_for: duration(Math.max(freshFor, Number(v) * 3)) } })}
      />
      <Select
        label={d.staleAfter}
        value={String(freshFor)}
        options={intervals(duration(every), freshFor).map((x) => ({ value: String(x), label: d.after(f.duration(x)) }))}
        onChange={(v) => onChange({ schedule: { ...def.schedule, fresh_for: duration(Number(v)) } })}
      />
      <Select label={d.area} value={listed ? area : 'own'} options={[...areas, { value: 'own', label: d.ownArea }]} onChange={(v) => onArea(v === 'own' ? '' : v)} />
      {!listed && <TextField label={d.bounds} hint={d.boundsHint} value={area} required placeholder="46, 40, 88, 56" onChange={(e) => onArea(e.target.value)} />}
      <Select label={d.theme} value={theme} options={[{ value: '', label: d.ownTheme }, ...themes]} onChange={(v) => onChange({ theme: v })} />
      <LookFields group={def.group} color={def.color} onGroup={(group) => onChange({ group })} onColor={(color) => onChange({ color })} />
    </>
  );
}
