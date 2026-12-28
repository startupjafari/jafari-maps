import { Button, ConfirmDialog, Dialog, Note, Select, Switch, TextField, toast } from '@jafari/maps-ui';
import { ArrowLeft, Check, Download, FileUp, KeyRound, Pencil, PlugZap, RefreshCw, Scan, Trash2, Users, X } from 'lucide-react';
import { mapState } from '../../../map/controller';
import { windowOf } from '../../layers/marks';
import { useEffect, useRef, useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { pictureDate } from '../../../i18n/satellite';
import { useFormat } from '../../../lib/format';
import { go } from '../../../lib/nav';
import {
  anyName, cancelSource, deleteKey, deleteSource, exportUrl, getRuns, getVersions, hasFailed, intervals, isBusy, patchSource, putKey, rollbackSource,
  type Run, type SourceState, type SourceVersion, syncSource, testSource, type TestReport,
  hasDate, hasDays, isRaster, readArea,
} from '../../../lib/sources';
import { AccessDialog } from '../../places/AccessDialog';
import { Failure } from '../../search/SearchSheet';
import { pictureProblem } from '../data/parts';
import { useLive } from '../data/useLive';
import { reject } from '../data/Versions';
import { Table, TableSkeleton } from '../Table';
import { ImportDialog } from './AddDialog';
import { KeyDialog } from './KeyDialog';
import { DayField, ModelFields } from './Loading';
import { amountOf, audience, droppedText, FormError, Link, nameOfSource, refused, sentence, sourceProblem, StateOf, themeName } from './parts';
import { Report } from './Report';
import { SourceForm } from './SourceForm';

type Ask = 'access' | 'key' | 'drop-key' | 'delete' | 'edit' | 'file' | { rollback: SourceVersion };

interface Props {
  source: SourceState;
  taken: readonly string[];
  manageable: boolean;
  onChange(): Promise<void>;
  onBack(): void;
}

/** Which part of the world is kept. */
function AreaField({ source: s, disabled, onSave }: { source: SourceState; disabled: boolean; onSave(area: SourceState['definition']['bbox'] | null): void }) {
  const d = useT().admin.sources;
  // Pictures keep their overview of the world: only what is closer moves.
  const closer = !!s.definition.raster?.detail;
  const fromMap = () => {
    const map = mapState.get().map;
    const v = map && windowOf(map)?.bbox;
    const box = v && [Math.max(-180, v[0]), v[1], Math.min(180, v[2]), v[3]].map((x) => +x.toFixed(2));
    if (box && readArea(box.join())) setText(box.join(', '));
  };
  const now = s.area?.join(', ') ?? '';
  const [text, setText] = useState(now);
  const [error, setError] = useState<string>();
  useEffect(() => setText(now), [now]);
  return (
    <form
      className="settings__row"
      onSubmit={(e) => {
        e.preventDefault();
        const area = readArea(text);
        if (text.trim() && !area) return setError(d.badArea);
        setError(undefined);
        onSave(area);
      }}
    >
      <TextField label={d.areaOf} hint={closer ? d.areaCloser : d.areaHint} error={error} value={text} placeholder={(s.definition.raster?.detail?.bbox ?? s.definition.bbox).join(', ')} disabled={disabled} onChange={(e) => setText(e.target.value)} />
      <Button variant="ghost" icon={Scan} disabled={disabled} onClick={fromMap}>
        {d.areaFromMap}
      </Button>
      {text.trim() !== now && (
        <Button type="submit" icon={Check} disabled={disabled}>
          {d.change}
        </Button>
      )}
    </form>
  );
}

export function SourcePage({ source: s, taken, manageable, onChange, onBack }: Props) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const { definition: def } = s;
  const { id, license } = def;
  const name = nameOfSource(s, lang);
  const heading = useRef<HTMLHeadingElement>(null);
  // The list has given way to a page: its title is read first.
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
    heading.current?.closest('.jm-dialog__body')?.scrollTo(0, 0);
  }, []);
  const runs = useLive((signal) => getRuns(id, signal));
  const versions = useLive((signal) => getVersions(id, signal));
  const mark = `${s.last_run?.id} ${s.last_run?.state} ${s.current?.version}`;
  const seen = useRef(mark);
  useEffect(() => {
    if (seen.current === mark) return;
    seen.current = mark;
    void runs.reload();
    void versions.reload();
  }, [mark, runs.reload, versions.reload]);

  const [ask, setAsk] = useState<Ask | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [report, setReport] = useState<TestReport | null>(null);
  const act = async (what: string, f: () => Promise<unknown>, said?: string) => {
    setBusy(what);
    try {
      await f();
      if (said) toast(said);
    } catch (e) {
      refused(e);
    }
    await onChange();
    setBusy(null);
  };

  /** Kept aside by the check of quality, or left after a return to an earlier one. */
  const newer = (v: SourceVersion) => !!s.current && v.version > s.current.version;
  /** The version that the last run brought and the check has not let in. */
  const isRefused = (v: SourceVersion) => s.last_run?.state === 'rejected' && newer(v) && v.version === (s.last_run.version ?? Math.max(...(versions.data ?? []).map((x) => x.version)));
  const held = versions.data?.find(isRefused);
  const tiles = isRaster(s);
  const running = isBusy(s);
  const closed = def.readiness === 'unavailable' || def.readiness === 'needs_agreement' || !license.store;
  /** Data that only comes with files and packages has nobody to ask. */
  const remote = !!def.request && s.blocked !== 'air_gapped';
  const can = manageable && !closed;
  const time = (x: number | null | undefined) => (x ? f.date(x * 1000, true) : '—');
  const keyed = s.blocked !== 'air_gapped' && (def.readiness === 'needs_key' || def.live === 'aircraft' || s.has_key);

  return (
    <>
      <div className="source__head">
        <Button variant="ghost" icon={ArrowLeft} onClick={onBack}>
          {d.all}
        </Button>
        <h2 ref={heading} tabIndex={-1}>
          {name}
        </h2>
        <p className="muted">{[themeName(t, def.theme), d.kind[def.kind], def.internal && d.internalShort, s.builtin ? d.builtin : d.own].filter(Boolean).join(', ')}</p>
        {anyName(def.about, lang) && <p className="source__about">{anyName(def.about, lang)}</p>}
      </div>
      {s.hides_builtin && <Note>{d.hidesBuiltin}</Note>}
      {closed ? (
        <Note tone="warning">
          <b>{sourceProblem(t, def.readiness === 'ready' || def.readiness === 'needs_key' ? 'license_forbids' : def.readiness)}</b>
          {anyName(def.reason, lang) && <span className="cap">{anyName(def.reason, lang)}</span>}
        </Note>
      ) : (
        <>
          {s.blocked && <Note tone="warning">{sourceProblem(t, s.blocked)}</Note>}
          {!running && hasFailed(s) && (
            <Note tone="warning">
              {d.failedAt(time(s.last_run!.finished ?? s.last_run!.started))} {whyFailed(t, lang, s.last_run!, tiles)}
              {held && (
                <span className="cap">
                  <Button disabled={!can} onClick={() => setAsk({ rollback: held })}>
                    {d.accept}
                  </Button>
                </span>
              )}
            </Note>
          )}
          {remote && (
            <div className="actions actions--start">
              {running ? (
                <Button icon={X} disabled={!can} loading={busy === 'sync'} onClick={() => void act('sync', () => cancelSource(id))}>
                  {d.cancel}
                </Button>
              ) : (
                <Button variant="primary" icon={RefreshCw} disabled={!can || !!s.blocked} loading={busy === 'sync'} onClick={() => void act('sync', () => syncSource(id), d.syncing)}>
                  {d.sync}
                </Button>
              )}
              <Button
                icon={PlugZap}
                disabled={!can || !!s.blocked}
                loading={busy === 'test'}
                onClick={() =>
                  void act('test', async () => {
                    setReport(null);
                    setReport(await testSource({ id }));
                  })
                }
              >
                {d.test}
              </Button>
              {!s.builtin && (
                <Button icon={Pencil} disabled={!can} onClick={() => setAsk('edit')}>
                  {d.editSource}
                </Button>
              )}
            </div>
          )}
          {!def.request && !s.builtin && (
            <div className="actions actions--start">
              <Button variant="primary" icon={FileUp} disabled={!can || running} onClick={() => setAsk('file')}>
                {d.newFile}
              </Button>
            </div>
          )}
          <div role="status" hidden={!report}>
            {report && <Report report={report} tiles={tiles} />}
          </div>
          <dl className="summary">
            <div>
              <dt>{d.state}</dt>
              <dd>
                <span>
                  <StateOf source={s} />
                </span>
              </dd>
            </div>
            <div>
              <dt>{tiles ? d.tiles : d.objects}</dt>
              <dd>
                <b className="jm-num">{s.current ? amountOf(t, s.current.objects, tiles, f.number) : '—'}</b>
                <span className="muted jm-num">{d.onDisk(f.bytes(s.bytes_on_disk))}</span>
              </dd>
            </div>
            <div>
              <dt>{def.kind === 'forecast' ? d.forecastTime : d.observed}</dt>
              <dd>
                <b className="jm-num">{hasDate(s) ? pictureDate(lang, s.current!.observed! * 1000, def.raster?.dated ?? 'day') : time(s.current?.observed)}</b>
                {s.current && <span className="muted jm-num">{d.checkedAt(time(s.current.fetched))}</span>}
              </dd>
            </div>
            <div>
              <dt>{d.next}</dt>
              <dd>
                <b className="jm-num">{running ? d.runState[s.last_run!.state] : s.enabled && s.next_run ? time(s.next_run) : d.noNext}</b>
                <span className="muted">{d.freshFor(f.duration(s.fresh_for))}</span>
              </dd>
            </div>
          </dl>
          <section className="block" aria-labelledby="src-settings">
            <h2 id="src-settings">{d.settings}</h2>
            <div className="settings">
              {remote && (
                <>
                  <Switch
                    label={d.scheduled}
                    hint={s.enabled ? d.scheduledOn : d.scheduledOff}
                    checked={s.enabled}
                    disabled={!can || busy === 'enabled' || (!s.enabled && !!s.blocked)}
                    onChange={(enabled) => void act('enabled', () => patchSource(id, { enabled }), enabled ? d.resumed : d.stopped)}
                  />
                  <div className="settings__row">
                    <Select
                      label={d.every}
                      value={String(s.every)}
                      disabled={!can || busy === 'every'}
                      options={intervals(def.schedule.at_least, s.every).map((x) => ({ value: String(x), label: d.everyTime(f.duration(x)) }))}
                      onChange={(v) => void act('every', () => patchSource(id, { every: Number(v) }), d.saved)}
                    />
                    <p className="jm-field__hint">{d.atLeast}</p>
                  </div>
                </>
              )}
              {remote && <AreaField source={s} disabled={!can || busy === 'area'} onSave={(area) => void act('area', () => patchSource(id, { area }), d.areaSaved)} />}
              {remote && <ModelFields source={s} disabled={!can || running} onChange={onChange} />}
              {remote && hasDays(s) && <DayField source={s} disabled={!can || running || !!s.blocked} onChange={onChange} />}
              {!s.access && !s.builtin && <Note tone="warning">{d.publicNow}</Note>}
              <div className="settings__line">
                <span>
                  {t.layers.access.title}
                  <span className="jm-switch__hint">
                    {audience(t, s.access)}
                    {s.access?.users && `, ${t.layers.access.some(s.access.users.length)}`}
                  </span>
                </span>
                <Button icon={Users} disabled={!can} onClick={() => setAsk('access')}>
                  {d.change}
                </Button>
              </div>
              {keyed && (
                <div className="settings__line">
                  <span>
                    {d.key}
                    <span className="jm-switch__hint">{s.has_key ? d.keySet : d.keyMissing}</span>
                  </span>
                  <span className="settings__buttons">
                    <Button icon={KeyRound} disabled={!can} onClick={() => setAsk('key')}>
                      {s.has_key ? d.keyReplace : d.keyEnter}
                    </Button>
                    {s.has_key && (
                      <Button icon={Trash2} variant="danger" disabled={!can} onClick={() => setAsk('drop-key')}>
                        {d.keyDrop}
                      </Button>
                    )}
                  </span>
                </div>
              )}
            </div>
          </section>
          <section className="block" aria-labelledby="src-runs">
            <h2 id="src-runs">{d.runs}</h2>
            {runs.data ? <Runs runs={runs.data} tiles={tiles} /> : runs.error ? <Failure error={runs.error} retry={() => void runs.reload()} /> : <TableSkeleton />}
          </section>
          <section className="block" aria-labelledby="src-versions">
            <h2 id="src-versions">{d.versions}</h2>
            {versions.data ? (
              <Versions list={versions.data} tiles={tiles} dated={hasDate(s) ? (def.raster?.dated ?? 'day') : null} held={held?.version} disabled={!can || running} onRollback={(v) => setAsk({ rollback: v })} />
            ) : versions.error ? (
              <Failure error={versions.error} retry={() => void versions.reload()} />
            ) : (
              <TableSkeleton />
            )}
          </section>
        </>
      )}
      <section className="block" aria-labelledby="src-license">
        <h2 id="src-license">{d.license}</h2>
        <p>
          <Link href={license.url}>{license.id}</Link>
          {license.attribution && <span className="cap muted">{license.attribution}</span>}
        </p>
        <ul className="rights">
          {(['store', 'redistribute', 'commercial'] as const).map((k) => (
            <li key={k} data-on={license[k] || undefined}>
              {license[k] ? <Check size={18} aria-hidden /> : <X size={18} aria-hidden />}
              <span>
                {d.rights[k]}: <span className="muted">{license[k] ? d.allowed : d.notAllowed}</span>
              </span>
            </li>
          ))}
        </ul>
        {license.notice && <p className="muted">{license.notice}</p>}
        {!closed && !license.redistribute && <p className="muted">{d.noExport}</p>}
        {license.redistribute && s.current && def.shape !== 'raster' && !def.cells && (
          <a className="jm-btn jm-btn--secondary" href={exportUrl(id)} download={`${id}.geojson`}>
            <Download size={18} aria-hidden />
            {d.export}
          </a>
        )}
      </section>
      {!s.builtin && (
        <section className="block" aria-labelledby="src-delete">
          <h2 id="src-delete">{d.deleteSource}</h2>
          <p className="muted">{d.deleteHint}</p>
          <Button variant="danger" icon={Trash2} disabled={!manageable || running} onClick={() => setAsk('delete')}>
            {d.deleteSource}
          </Button>
        </section>
      )}

      {ask === 'access' && (
        <AccessDialog
          everyone
          name={name}
          access={s.access}
          save={async (access) => {
            await patchSource(id, { access });
            await onChange();
          }}
          onClose={() => setAsk(null)}
        />
      )}
      {ask === 'key' && (
        <KeyDialog
          title={`${d.key}: ${name}`}
          label={d.key}
          hint={d.keyHint}
          onSave={(key) => putKey(id, key)}
          onClose={() => setAsk(null)}
          onSaved={() => {
            setAsk(null);
            toast(d.keySaved);
            void onChange();
          }}
        />
      )}
      {ask === 'edit' && (
        <SourceForm
          initial={def}
          taken={taken}
          onClose={() => setAsk(null)}
          onDone={() => {
            setAsk(null);
            toast(d.saved);
            void onChange();
          }}
        />
      )}
      {ask === 'file' && (
        <ImportDialog
          target={s}
          onClose={() => setAsk(null)}
          onDone={() => {
            setAsk(null);
            toast(d.saved);
            void onChange();
          }}
        />
      )}
      {ask === 'drop-key' && (
        <ConfirmDialog title={d.keyDelete} text={d.keyDeleteText} confirm={t.app.delete} cancel={t.app.cancel} onClose={() => setAsk(null)} onConfirm={() => deleteKey(id).then(onChange, reject)} />
      )}
      {ask === 'delete' && (
        <ConfirmDialog
          title={d.deleteTitle}
          text={d.deleteText(name)}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setAsk(null)}
          onConfirm={() =>
            deleteSource(id).then(() => {
              toast(t.admin.center.deleted);
              go({ source: null });
              return onChange();
            }, reject)
          }
        />
      )}
      {ask !== null && typeof ask === 'object' && (
        <SwitchVersion
          to={ask.rollback}
          tiles={tiles}
          forward={newer(ask.rollback)}
          refused={isRefused(ask.rollback) ? sourceProblem(t, s.last_run!.error ?? 'rejected') : null}
          scheduled={s.enabled}
          onClose={() => setAsk(null)}
          onConfirm={async (pause) => {
            // First the schedule: otherwise a run could slip in between.
            if (pause) await patchSource(id, { enabled: false });
            await rollbackSource(id, ask.rollback.version);
            setAsk(null);
            toast(t.admin.center.activated(String(ask.rollback.version)));
            await onChange();
          }}
        />
      )}
    </>
  );
}

interface SwitchProps {
  to: SourceVersion;
  tiles: boolean;
  forward: boolean;
  /** Why the check of quality has not let this version in. */
  refused: string | null;
  scheduled: boolean;
  onClose(): void;
  onConfirm(pause: boolean): Promise<void>;
}

function SwitchVersion({ to, tiles, forward, refused: why, scheduled, onClose, onConfirm }: SwitchProps) {
  const t = useT();
  const f = useFormat();
  const d = t.admin.sources;
  const again = scheduled && !forward;
  const [pause, setPause] = useState(again);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const title = why ? d.acceptTitle(to.version) : forward ? d.activateTitle(to.version) : d.rollbackTitle(to.version);
  return (
    <Dialog title={title} closeLabel={t.app.close} onClose={onClose}>
      {why && (
        <Note tone="warning">
          <b>{d.notAccepted}</b>
          <span className="cap">{why}</span>
        </Note>
      )}
      <p>{d.versionText(d.amount(to.objects, tiles), f.date(to.fetched * 1000, true))}</p>
      {again && <Switch label={d.pauseToo} hint={pause ? d.pauseOn : d.pauseOff} checked={pause} onChange={setPause} />}
      <FormError>{error}</FormError>
      <div className="jm-dialog__foot">
        <Button onClick={onClose}>{t.app.cancel}</Button>
        <Button
          variant="primary"
          loading={busy}
          onClick={async () => {
            setBusy(true);
            setError(null);
            try {
              await onConfirm(pause);
            } catch (e) {
              setError(sentence(e));
              setBusy(false);
            }
          }}
        >
          {why ? d.accept : forward ? t.admin.center.activate : t.admin.center.rollback}
        </Button>
      </div>
    </Dialog>
  );
}

/** A run that took a file has another reason than an answer from the network. */
const whyFailed = (t: ReturnType<typeof useT>, lang: ReturnType<typeof useLang>, r: Run, tiles: boolean) => (tiles && r.cause === 'file' ? pictureProblem(t, lang, r.error) : sourceProblem(t, r.error ?? r.state));

const SHOWN = 5;

function Runs({ runs, tiles }: { runs: readonly Run[]; tiles: boolean }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const [all, setAll] = useState(false);
  if (!runs.length) return <p className="muted empty">{d.noRuns}</p>;
  const bad = (r: Run) => r.state === 'failed' || r.state === 'rejected';
  return (
    <>
      <Table
        label={d.runs}
        rows={all ? runs : runs.slice(0, SHOWN)}
        rowKey={(r) => String(r.id)}
        columns={[
          {
            key: 'when',
            label: t.admin.audit.when,
            num: true,
            cell: (r) => (
              <>
                <span className="line">{f.date(r.started * 1000, true)}</span>
                <span className="line muted">{(d.cause as Record<string, string>)[r.cause] ?? r.cause}</span>
              </>
            ),
          },
          {
            key: 'result',
            label: d.result,
            cell: (r) => (
              <>
                <span className={bad(r) ? 'danger' : undefined}>{d.runState[r.state]}</span>
                {bad(r) && <span className="line wrap">{whyFailed(t, lang, r, tiles)}</span>}
              </>
            ),
          },
          { key: 'read', label: d.read, num: true, cell: (r) => <span className="line">{amountOf(t, r.read, tiles, f.number)}</span> },
          { key: 'added', label: d.added, num: true, cell: (r) => <span className="line">{amountOf(t, r.added, tiles, f.number)}</span> },
          { key: 'changed', label: d.changed, num: true, cell: (r) => <span className="line">{amountOf(t, r.changed, tiles, f.number)}</span> },
          { key: 'removed', label: d.removed, num: true, cell: (r) => <span className="line">{amountOf(t, r.removed, tiles, f.number)}</span> },
          { key: 'dropped', label: d.droppedTitle, num: true, cell: (r) => <span className="wrap">{droppedText(t, r.dropped, f.number) || '0'}</span> },
          { key: 'bytes', label: d.traffic, num: true, cell: (r) => <span className="line">{f.bytes(r.bytes)}</span> },
        ]}
      />
      {!all && runs.length > SHOWN && <Button onClick={() => setAll(true)}>{t.app.more}</Button>}
    </>
  );
}

/** Pictures by days have a version for every day. */
const DAYS = 10;

function Versions({ list, tiles, dated, held, disabled, onRollback }: { list: readonly SourceVersion[]; tiles: boolean; /** Of pictures: what their date is exact to. */ dated: 'day' | 'month' | 'year' | null; held: number | undefined; disabled: boolean; onRollback(v: SourceVersion): void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const [all, setAll] = useState(false);
  if (!list.length) return <p className="muted empty">{d.noVersions}</p>;
  const time = (x: number | null) => <span className="line">{x ? f.date(x * 1000, true) : '—'}</span>;
  const now = list.find((v) => v.current)?.version ?? 0;
  const word = (v: SourceVersion) => (v.version === held ? d.accept : v.version > now ? t.admin.center.activate : t.admin.center.rollback);
  const rows = [...list].sort((a, b) => b.version - a.version);
  // The one in use is not hidden behind "Show more".
  const first = Math.max(DAYS, rows.findIndex((v) => v.current) + 1);
  return (
    <>
      <Table
        label={d.versions}
        rows={all ? rows : rows.slice(0, first)}
        rowKey={(v) => String(v.version)}
        columns={[
          {
            key: 'version',
            label: t.admin.center.version,
            num: true,
            cell: (v) => (
              <span className="line">
                <b>{v.version}</b>
                {v.current && <span className="tag tag--accent">{t.admin.center.current}</span>}
                {v.version === held && <span className="tag tag--warning">{d.runState.rejected}</span>}
              </span>
            ),
          },
          { key: 'objects', label: tiles ? d.tiles : d.objects, num: true, cell: (v) => <span className="line">{amountOf(t, v.objects, tiles, f.number)}</span> },
          { key: 'observed', label: d.observed, num: true, cell: (v) => (dated && v.observed ? <span className="line">{pictureDate(lang, v.observed * 1000, dated)}</span> : time(v.observed)) },
          { key: 'fetched', label: d.fetched, num: true, cell: (v) => time(v.fetched) },
        ]}
        actions={(v) =>
          !v.current && (
            <Button disabled={disabled} aria-label={`${word(v)}: ${v.version}`} onClick={() => onRollback(v)}>
              {word(v)}
            </Button>
          )
        }
      />
      {!all && rows.length > first && <Button onClick={() => setAll(true)}>{t.app.more}</Button>}
    </>
  );
}
