import { Button, ConfirmDialog, IconButton, Note, Select, State, TextField, toast } from '@jafari/maps-ui';
import { Pencil, Plus, Radio, SearchX, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { getStatus } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { go, useNav } from '../../../lib/nav';
import { anyName, deleteTheme, getSources, getThemes, hasFailed, isBusy, isRaster, SHELVES, shelfOf, type SourceState, summarize, type Theme } from '../../../lib/sources';
import { Failure } from '../../search/SearchSheet';
import { CenterSkeleton } from '../data/DataCenter';
import { useLive } from '../data/useLive';
import { reject } from '../data/Versions';
import { type Column, Table } from '../Table';
import { AddDialog } from './AddDialog';
import { amountOf, audience, nameOfSource, sentence, StateOf, themeName } from './parts';
import { SourcePage } from './SourcePage';
import { ThemeDialog } from './ThemeDialog';

/** A run is watched closely; the schedule of the server is looked at now and then. */
const pace = (list: SourceState[] | undefined) => (list?.some(isBusy) ? 1500 : 30_000);

const FILTERS = ['all', 'current', 'local', 'stale', 'unavailable', 'empty', 'failed'] as const;
type Filter = (typeof FILTERS)[number];

export function SourcesTab() {
  const t = useT();
  const d = t.admin.sources;
  const id = useNav((n) => n.source);
  const sources = useLive(getSources, pace);
  const themes = useLive(getThemes);
  const status = useLive(getStatus);
  const [adding, setAdding] = useState(false);
  const [theme, setTheme] = useState<Theme | null>(null);
  if (!sources.data) return sources.error ? <Failure error={sources.error} retry={() => void sources.reload()} /> : <CenterSkeleton />;
  const list = sources.data;
  const manageable = status.data?.manageable ?? false;
  const notes = (
    <>
      {sources.error && (
        <div role="status">
          <Note tone="warning">{sources.error.code === 'offline' ? t.admin.center.stale : explain(sources.error).title}</Note>
        </div>
      )}
      {status.data && !manageable && <Note tone="warning">{d.locked}</Note>}
      {status.data?.mode === 'air-gapped' && <Note>{d.airGapped}</Note>}
    </>
  );
  const taken = list.map((s) => s.definition.id);
  const back = () => go({ source: null });
  if (id !== null) {
    const open = list.find((s) => s.definition.id === id);
    if (!open) return <State icon={SearchX} title={d.gone} text={d.goneText} action={<Button onClick={back}>{d.all}</Button>} />;
    return (
      <>
        {notes}
        <SourcePage key={id} source={open} taken={taken} manageable={manageable} onChange={sources.reload} onBack={back} />
      </>
    );
  }
  return (
    <>
      <Summary list={list} />
      {notes}
      <Catalogue list={list} manageable={manageable} onAdd={() => setAdding(true)} />
      <Themes list={themes.data} error={themes.error} sources={list} manageable={manageable} onEdit={setTheme} onChange={themes.reload} />
      {adding && (
        <AddDialog
          taken={taken}
          sources={list}
          onClose={() => setAdding(false)}
          onSource={async (s) => {
            setAdding(false);
            await sources.reload();
            go({ source: s.definition.id });
          }}
          onTheme={() => {
            setAdding(false);
            void themes.reload();
          }}
        />
      )}
      {theme && (
        <ThemeDialog
          theme={theme}
          sources={list}
          onClose={() => setTheme(null)}
          onSaved={() => {
            setTheme(null);
            void themes.reload();
          }}
        />
      )}
    </>
  );
}

function Summary({ list }: { list: readonly SourceState[] }) {
  const t = useT();
  const f = useFormat();
  const { sum, enabledOf } = t.admin.sources;
  const s = useMemo(() => summarize(list), [list]);
  return (
    <dl className="summary summary--five">
      <div>
        <dt>{sum.sources}</dt>
        <dd>
          <b className="jm-num">{enabledOf(f.number(s.enabled), f.number(s.sources))}</b>
        </dd>
      </div>
      <div>
        <dt>{sum.objects}</dt>
        <dd>
          <b className="jm-num">{f.number(s.objects)}</b>
        </dd>
      </div>
      <div>
        <dt>{sum.failed}</dt>
        <dd>
          <b className={s.failed ? 'jm-num danger' : 'jm-num'}>{f.number(s.failed)}</b>
        </dd>
      </div>
      <div>
        <dt>{sum.duplicates}</dt>
        <dd>
          <b className="jm-num">{f.number(s.duplicates)}</b>
          <span className="muted">{sum.duplicatesHint}</span>
        </dd>
      </div>
      <div>
        <dt>{sum.bytes}</dt>
        <dd>
          <b className="jm-num">{f.bytes(s.bytes)}</b>
        </dd>
      </div>
    </dl>
  );
}

function Catalogue({ list, manageable, onAdd }: { list: readonly SourceState[]; manageable: boolean; onAdd(): void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const [q, setQ] = useState('');
  const [filter, setFilter] = useState<Filter>('all');
  const word = q.trim().toLowerCase();
  const found = list.filter((s) => {
    if (filter === 'failed' ? !hasFailed(s) : filter !== 'all' && s.status !== filter) return false;
    const { id, names, theme, license } = s.definition;
    return !word || [id, theme, themeName(t, theme) ?? '', license.attribution, ...Object.values(names)].some((x) => x?.toLowerCase().includes(word));
  });
  const time = (s: number | null | undefined) => (s ? f.date(s * 1000, true) : '—');
  const label = (x: Filter) => (x === 'all' ? d.anyState : x === 'failed' ? d.withError : t.catalog.status[x]);

  const name: Column<SourceState> = {
    key: 'name',
    label: d.name,
    cell: (s) => (
      <>
        <b className="line">{nameOfSource(s, lang)}</b>
        <span className="muted wrap">{[themeName(t, s.definition.theme), d.kind[s.definition.kind], s.definition.internal && d.internalShort].filter(Boolean).join(', ')}</span>
      </>
    ),
  };
  const live: Column<SourceState>[] = [
    name,
    { key: 'state', label: d.state, cell: (s) => <StateOf source={s} /> },
    { key: 'objects', label: d.objects, num: true, cell: (s) => <span className="line">{s.current ? amountOf(t, s.current.objects, isRaster(s), f.number) : '—'}</span> },
    {
      key: 'time',
      label: d.dataTime,
      num: true,
      cell: (s) => (
        <>
          <span className="line">{time(s.current?.observed)}</span>
          {s.current && <span className="line muted">{d.checkedAt(time(s.current.fetched))}</span>}
        </>
      ),
    },
    { key: 'next', label: d.next, num: true, cell: (s) => <span className="line">{s.enabled ? time(s.next_run) : '—'}</span> },
    { key: 'size', label: t.admin.center.size, num: true, cell: (s) => <span className="line">{f.bytes(s.bytes_on_disk)}</span> },
  ];
  const quiet = (why: boolean): Column<SourceState>[] => [
    name,
    {
      key: 'about',
      label: why ? d.why : d.about,
      cell: ({ definition: x }) => <span className="wrap">{anyName(why ? x.reason : x.about, lang) || anyName(why ? x.about : x.reason, lang, '—')}</span>,
    },
    { key: 'license', label: d.license, cell: (s) => <span className="wrap">{s.definition.license.id}</span> },
  ];
  return (
    <>
      <div className="admin__filter">
        <TextField label={d.search} type="search" value={q} onChange={(e) => setQ(e.target.value)} />
        <Select<Filter> label={d.state} value={filter} onChange={setFilter} options={FILTERS.map((x) => ({ value: x, label: label(x) }))} />
        <Button variant="primary" icon={Plus} disabled={!manageable} onClick={onAdd}>
          {d.add}
        </Button>
      </div>
      {!list.length ? (
        <State icon={Radio} title={d.none} text={d.noneText} />
      ) : !found.length ? (
        <State
          icon={SearchX}
          title={d.nothing}
          action={
            <Button
              onClick={() => {
                setQ('');
                setFilter('all');
              }}
            >
              {d.reset}
            </Button>
          }
        />
      ) : (
        SHELVES.map((shelf) => {
          const rows = found.filter((s) => shelfOf(s) === shelf);
          if (!rows.length) return null;
          return (
            <section key={shelf} className="block" aria-labelledby={`shelf-${shelf}`}>
              <div className="block__head">
                <h2 id={`shelf-${shelf}`}>
                  {d.shelf[shelf]} <span className="muted jm-num">{f.number(rows.length)}</span>
                </h2>
                <p className="muted">{d.shelfText[shelf]}</p>
              </div>
              <Table
                label={d.shelf[shelf]}
                rows={rows}
                rowKey={(s) => s.definition.id}
                columns={shelf === 'on' ? live : quiet(shelf === 'key' || shelf === 'unavailable')}
                actions={(s) => (
                  <Button aria-label={`${d.open}: ${nameOfSource(s, lang)}`} onClick={() => go({ source: s.definition.id })}>
                    {d.open}
                  </Button>
                )}
              />
            </section>
          );
        })
      )}
    </>
  );
}

interface ThemesProps {
  list: Theme[] | undefined;
  error: unknown;
  sources: readonly SourceState[];
  manageable: boolean;
  onEdit(t: Theme): void;
  onChange(): Promise<void>;
}
function Themes({ list, error, sources, manageable, onEdit, onChange }: ThemesProps) {
  const t = useT();
  const lang = useLang();
  const d = t.admin.sources;
  const [remove, setRemove] = useState<Theme | null>(null);
  if (!list?.length && !error) return null;
  const from = (x: Theme) => {
    if (!x.source) return d.fromMap(x.classes.length);
    const s = sources.find((y) => y.definition.id === x.source);
    return s ? nameOfSource(s, lang) : x.source;
  };
  return (
    <section className="block" aria-labelledby="own-layers">
      <h2 id="own-layers">{d.ownLayers}</h2>
      {!list ? (
        <Note tone="warning">{sentence(error)}</Note>
      ) : (
        <Table
          label={d.ownLayers}
          rows={list}
          rowKey={(x) => x.id}
          columns={[
            {
              key: 'name',
              label: d.name,
              cell: (x) => (
                <span className="dot-name">
                  <i style={{ background: x.color }} aria-hidden />
                  <b>{anyName(x.names, lang, x.id)}</b>
                </span>
              ),
            },
            { key: 'group', label: d.group, cell: (x) => (d.groups as Record<string, string>)[x.group] ?? x.group },
            { key: 'from', label: d.from, cell: from },
            // A layer over a closed source is closed with it.
            { key: 'access', label: t.layers.access.title, cell: (x) => audience(t, x.access ?? sources.find((y) => y.definition.id === x.source)?.access ?? null) },
          ]}
          actions={(x) => (
            <>
              <IconButton label={`${t.app.edit}: ${anyName(x.names, lang, x.id)}`} icon={Pencil} disabled={!manageable} onClick={() => onEdit(x)} />
              <IconButton label={`${t.app.delete}: ${anyName(x.names, lang, x.id)}`} icon={Trash2} disabled={!manageable} onClick={() => setRemove(x)} />
            </>
          )}
        />
      )}
      {remove && (
        <ConfirmDialog
          title={d.deleteLayer}
          text={d.deleteLayerText(anyName(remove.names, lang, remove.id))}
          confirm={t.app.delete}
          cancel={t.app.cancel}
          onClose={() => setRemove(null)}
          onConfirm={() =>
            deleteTheme(remove.id).then(() => {
              toast(t.admin.center.deleted);
              return onChange();
            }, reject)
          }
        />
      )}
    </section>
  );
}
