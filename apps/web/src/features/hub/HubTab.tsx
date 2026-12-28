import type { Bounds } from '@jafari/maps';
import { Button, Note, Select, State, TextField, toast } from '@jafari/maps-ui';
import { Download, FileUp, Lock, SearchX } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useLang, useT } from '../../i18n';
import { countryOptions } from '../../i18n/countries';
import { hubDict } from '../../i18n/hub';
import { loadDatasets, useDataset, useLoad } from '../../lib/data';
import { getHistory, getJobs, getStatus, getUpdates, isLive, type Job } from '../../lib/datacenter';
import { explain } from '../../lib/errors';
import { useFormat } from '../../lib/format';
import { canInstall, failures, getHub, type HubFilter, type HubItem, installHub, itemOfPackage, KINDS, licenseName, licensesOf, MOST, named, NO_FILTER, queriesOf, STATES, totalOf } from '../../lib/hub';
import { go } from '../../lib/nav';
import { getSources, hasFailed, isBusy } from '../../lib/sources';
import { useMap, viewBounds } from '../../map/controller';
import { CenterSkeleton, pace } from '../admin/data/DataCenter';
import { leadTo } from '../admin/data/landing';
import { problem } from '../admin/data/parts';
import { useEnded } from '../admin/data/useEnded';
import { useLive } from '../admin/data/useLive';
import { sourceProblem } from '../admin/sources/parts';
import { type Column, Table } from '../admin/Table';
import { Failure } from '../search/SearchSheet';
import { HubPage } from './HubPage';
import { InstallDialog } from './InstallDialog';
import { type Around, DateCell, fullTitle, reasonText, refusal, SizeCell, titleOf, VersionCell } from './parts';
import { Running } from './Running';
import { areaText, choose, hubUi, setFilter, useHubUi } from './store';
import './hub.css';

/** Everything this server has or can get, in one list. */
export function HubTab() {
  const t = useT();
  const lang = useLang();
  const c = hubDict[lang];
  const map = useDataset();
  const status = useLive(getStatus);
  const hub = useLive((s) => getHub(NO_FILTER, s), (h) => (h?.items.some((i) => i.busy) ? 2500 : null));
  const updates = useLive(getUpdates);
  const sources = useLive(getSources, (l) => (l?.some((s) => isBusy(s) && hubUi.get().ordered.includes(s.definition.id)) ? 1500 : null));
  const history = useLive(getHistory);
  const jobs = useLive(getJobs, pace);
  const [order, setOrder] = useState<HubItem[] | null>(null);
  const open = useHubUi((s) => s.open);
  const chosen = useHubUi((s) => s.chosen);
  const ordered = useHubUi((s) => s.ordered);

  const refresh = useCallback(
    async () => void (await Promise.all([status, hub, updates, sources, history, jobs].map((x) => x.reload()))),
    [status.reload, hub.reload, updates.reload, sources.reload, history.reload, jobs.reload],
  );
  const items = useMemo(() => hub.data && named(hub.data.items, updates.data?.packages ?? [], sources.data ?? []), [hub.data, updates.data, sources.data]);
  const itemOf = useCallback(
    (file: string) => {
      const p = updates.data?.packages?.find((x) => x.file === file);
      return p && items?.find((i) => i.id === itemOfPackage(p));
    },
    [updates.data, items],
  );
  const nameOf = (j: Job) => {
    const i = itemOf(j.target);
    return i ? fullTitle(c, i, lang) : j.target;
  };

  useEnded(jobs.data, (ended) => {
    const told = new Set<string>();
    const reasons = failures(jobs.data ?? []);
    // The download comes first: what waited for it only repeats its failure.
    for (const j of [...ended].sort((a, b) => a.kind.localeCompare(b.kind))) {
      const name = nameOf(j);
      if (told.has(name)) continue;
      if (j.state === 'failed' && !reasons.includes(j)) continue;
      if (j.state === 'failed') toast(`${t.admin.center.failedJob(name)}. ${problem(t, j.error)}`, { tone: 'error' });
      else if (j.state !== 'done' || j.kind !== 'install' || jobs.data?.some((x) => isLive(x) && nameOf(x) === name)) continue;
      else toast(c.done(name));
      told.add(name);
    }
    void refresh();
    // The map under this window still shows the version it was opened with.
    if (ended.some((j) => j.kind === 'install' && j.state === 'done')) void loadDatasets(map?.id ?? null);
  });
  // The same for the sources asked for here; one that failed stays in sight.
  useEffect(() => {
    const ready = ordered.filter((id) => {
      const s = sources.data?.find((x) => x.definition.id === id);
      return !s || !(isBusy(s) || hasFailed(s));
    });
    if (!ready.length) return;
    for (const id of ready) {
      const i = items?.find((x) => x.id === `source:${id}`);
      if (i) toast(c.sourceDone(titleOf(i, lang)));
    }
    hubUi.set({ ordered: ordered.filter((id) => !ready.includes(id)) });
    void refresh();
  }, [sources.data]);

  /** Whether the order was taken. */
  const install = async (ids: readonly string[]): Promise<boolean> => {
    try {
      const r = await installHub(ids);
      const begun = r.sources.filter((s) => !s.error).map((s) => s.source);
      for (const s of r.sources) {
        const i = items?.find((x) => x.id === `source:${s.source}`);
        if (s.error) toast(c.sourceRefused(i ? titleOf(i, lang) : s.source, sourceProblem(t, s.error)), { tone: 'error' });
      }
      if (r.jobs.length || begun.length) toast(c.started);
      else if (!r.sources.length) toast(c.nothingToDo);
      choose(ids, false);
      // How a source ended is looked for only in answers that came after the order.
      void refresh().then(() => {
        if (!begun.length) return;
        hubUi.set({ ordered: [...new Set([...hubUi.get().ordered, ...begun])] });
        void sources.reload();
      });
      return true;
    } catch (e) {
      toast(refusal(c, e), { tone: 'error' });
      await refresh();
      return false;
    }
  };

  if (hub.error?.code === 'data_locked' && !hub.data) return <State icon={Lock} title={t.admin.center.locked} text={t.admin.center.lockedText} />;
  if (!hub.data || !items) return hub.error ? <Failure error={hub.error} retry={() => void hub.reload()} /> : <CenterSkeleton />;
  const { repository, disk } = hub.data;
  const manageable = status.data?.manageable ?? false;
  const closed = status.data?.mode === 'air-gapped';
  const around: Around = { hub: { ...hub.data, items }, datasets: status.data?.datasets ?? [], packages: updates.data?.packages ?? [], sources: sources.data ?? [] };
  const stale = hub.error ?? jobs.error;
  const picked = items.filter((i) => chosen.has(i.id) && canInstall(i));
  const running = <Running jobs={jobs.data ?? []} items={items} sources={around.sources} itemOf={itemOf} onJobs={jobs.reload} onSources={sources.reload} onAgain={install} nameOf={nameOf} />;
  const dialog = order && (
    <InstallDialog
      items={order}
      total={totalOf(order, around.packages)}
      disk={disk}
      onClose={() => setOrder(null)}
      onInstall={async () => {
        if (await install(order.map((i) => i.id))) setOrder(null);
      }}
    />
  );
  if (open !== null)
    return (
      <>
        {running}
        <HubPage key={open} id={open} around={around} history={history.data ?? []} manageable={manageable} onInstall={(i) => setOrder([i])} onChange={refresh} />
        {dialog}
      </>
    );
  return (
    <>
      {stale && (
        <div role="status">
          <Note tone="warning">{stale.code === 'offline' ? t.admin.center.stale : explain(stale).title}</Note>
        </div>
      )}
      {status.data && !manageable && <Note tone="warning">{t.admin.center.lockedText}</Note>}
      {status.data && <Supply closed={closed} repository={repository} disk={disk} />}
      {running}
      <Catalogue around={around} manageable={manageable} onInstall={() => setOrder(picked)} picked={picked} />
      {dialog}
    </>
  );
}

/** Where new data come from, and what to do when they cannot come by themselves. */
function Supply({ closed, repository: r, disk }: { closed: boolean; repository: Around['hub']['repository']; disk: Around['hub']['disk'] }) {
  const t = useT();
  const c = hubDict[useLang()];
  const f = useFormat();
  const carry = closed || !r.configured;
  return (
    <section className="hub__supply" aria-label={c.origins.repository}>
      <p className="muted">
        {c.about} <span className="jm-num">{t.admin.center.free(f.bytes(disk.free), f.bytes(disk.total))}.</span> {r.checked && !r.error && c.checked(f.date(r.checked, true))}
      </p>
      {r.error && (
        <div role="alert">
          <Note tone="warning">
            {c.repositoryFailed} {problem(t, r.error === 'bad_signature' || r.error === 'untrusted' ? 'repository_signature' : r.error)}
          </Note>
        </div>
      )}
      <div className="hub__carry">
        {carry && <Note>{!closed ? c.carryOpen : r.configured ? c.carryClosedRepo : c.carryClosed}</Note>}
        {(carry || r.error) && (
          <div className="settings__buttons">
            {carry && (
              <Button icon={FileUp} variant={r.configured ? 'secondary' : 'primary'} onClick={() => leadTo('dc-packages')}>
                {c.carry}
              </Button>
            )}
            {r.error && <Button onClick={() => leadTo('dc-updates')}>{c.repository}</Button>}
          </div>
        )}
      </div>
    </section>
  );
}

const MB = 1024 ** 2;
const SIZES = [10 * MB, 100 * MB, 1024 * MB, 10 * 1024 * MB] as const;

function Filters({ items, filter: x }: { items: readonly HubItem[]; filter: HubFilter }) {
  const lang = useLang();
  const c = hubDict[lang];
  const f = useFormat();
  const map = useMap();
  const countries = useMemo(() => countryOptions(lang), [lang]);
  const licenses = useMemo(() => [...new Set(items.flatMap((i) => licensesOf(i.license)))].sort((a, b) => licenseName(a).localeCompare(licenseName(b))), [items]);
  const area = (v: string) => {
    if (v === '') return setFilter({ bbox: null });
    if (v === 'view') {
      const bbox: Bounds | null = viewBounds();
      return bbox ? setFilter({ bbox }) : toast(c.frameFailed, { tone: 'error' });
    }
    if (v !== 'draw') return;
    hubUi.set({ drawing: true });
    go({ admin: null, panel: null });
  };
  return (
    <div className="hub__filter" role="search" aria-label={c.filters}>
      <TextField label={c.search} type="search" value={x.q} maxLength={100} onChange={(e) => setFilter({ q: e.target.value })} />
      <Select<HubFilter['group']> label={c.group} value={x.group} onChange={(group) => setFilter({ group })} options={[{ value: '', label: c.allGroups }, ...KINDS.map((k) => ({ value: k, label: c.groups[k] }))]} />
      <Select<HubFilter['state']> label={c.state} value={x.state} onChange={(state) => setFilter({ state })} options={[{ value: '', label: c.anyState }, ...STATES.map((s) => ({ value: s, label: c.states[s] }))]} />
      <Select label={c.country} value={x.country} onChange={(country) => setFilter({ country })} options={[{ value: '', label: c.anyCountry }, ...countries]} />
      <Select
        label={c.area}
        value={x.bbox ? 'set' : ''}
        disabled={!map && !x.bbox}
        onChange={area}
        options={[{ value: '', label: c.anyArea }, ...(x.bbox ? [{ value: 'set', label: c.drawn }] : []), ...(map ? [{ value: 'view', label: c.view }, { value: 'draw', label: c.draw }] : [])]}
      />
      <Select label={c.license} value={x.license} onChange={(license) => setFilter({ license })} options={[{ value: '', label: c.anyLicense }, ...licenses.map((l) => ({ value: l, label: licenseName(l) }))]} />
      <Select label={c.size} value={String(x.max)} onChange={(v) => setFilter({ max: Number(v) })} options={[{ value: '0', label: c.anySize }, ...SIZES.map((s) => ({ value: String(s), label: c.upTo(f.bytes(s)) }))]} />
    </div>
  );
}

/** Of what nobody offers there is only a name and a reason: no rows of dashes. */
const known = (i: HubItem) => i.version !== null || i.bytes !== null || i.state !== 'unavailable';
const SHOWN = 8;
const NEXT = 40;

function Catalogue({ around, manageable, picked, onInstall }: { around: Around; manageable: boolean; picked: readonly HubItem[]; onInstall(): void }) {
  const t = useT();
  const lang = useLang();
  const c = hubDict[lang];
  const f = useFormat();
  const { items } = around.hub;
  const filter = useHubUi((s) => s.filter);
  const chosen = useHubUi((s) => s.chosen);
  const [shown, setShown] = useState<Record<string, number>>({});
  const key = JSON.stringify(queriesOf(filter));
  const filtered = key !== '[""]';
  // Asked again whenever the whole list has changed.
  const round = useRef({ items, n: 0 });
  if (round.current.items !== items) round.current = { items, n: round.current.n + 1 };
  const found = useLoad(filtered ? `${key} ${round.current.n}` : null, async (s) => ({ key, ids: (await getHub(filter, s)).items.map((i) => i.id) }), { keep: true, delay: 250 });
  useEffect(() => setShown({}), [key]);
  const by = useMemo(() => new Map(items.map((i) => [i.id, i])), [items]);
  const rows = !filtered ? items : found.data?.ids.flatMap((id) => by.get(id) ?? []);
  const full = picked.length >= MOST;

  const columns: Column<HubItem>[] = [
    {
      key: 'name',
      label: c.name,
      cell: (i) => {
        const why = reasonText(t, c, i, around);
        return (
          <label className="hub__name">
            <input type="checkbox" aria-label={c.pick(fullTitle(c, i, lang))} checked={chosen.has(i.id) && canInstall(i)} disabled={!manageable || !canInstall(i) || (full && !chosen.has(i.id))} onChange={(e) => choose([i.id], e.target.checked)} />
            <span>
              <b className="line">{titleOf(i, lang)}</b>
              <span className="line muted wrap">
                {c.kind[i.kind]}
                {i.busy && <span className="tag tag--accent">{c.busy}</span>}
              </span>
              {why && <span className="line wrap hub__why">{why}</span>}
            </span>
          </label>
        );
      },
    },
    { key: 'version', label: c.version, num: true, cell: (i) => known(i) && <VersionCell item={i} /> },
    { key: 'dated', label: c.dated, num: true, cell: (i) => known(i) && <DateCell item={i} around={around} /> },
    { key: 'size', label: c.size, num: true, cell: (i) => known(i) && <SizeCell item={i} /> },
    { key: 'license', label: c.license, cell: (i) => <span className="wrap">{licensesOf(i.license).map(licenseName).join(', ') || '—'}</span> },
    { key: 'origin', label: c.origin, cell: (i) => <span className="wrap">{c.origins[i.origin ?? 'none']}</span> },
  ];

  return (
    <>
      <Filters items={items} filter={filter} />
      {filtered && (
        <div className="admin__tools hub__found">
          <p className="muted" role="status">
            {rows && !found.loading && c.found(rows.length)}
            {filter.bbox && <span className="line">{c.areaNow(areaText(filter.bbox))}</span>}
            {filter.max > 0 && <span className="line">{c.sizeNote}</span>}
          </p>
          <Button onClick={() => hubUi.set({ filter: NO_FILTER })}>{c.reset}</Button>
        </div>
      )}
      {found.error ? (
        <Failure error={found.error} retry={found.reload} />
      ) : !rows ? (
        <CenterSkeleton />
      ) : !rows.length ? (
        <State icon={SearchX} title={c.nothing} text={c.nothingText} />
      ) : (
        STATES.map((state) => {
          const shelf = rows.filter((i) => i.state === state).sort((a, b) => KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) || titleOf(a, lang).localeCompare(titleOf(b, lang), lang));
          if (!shelf.length) return null;
          const most = shown[state] ?? SHOWN;
          const able = state === 'installed' ? [] : shelf.filter(canInstall).slice(0, MOST);
          return (
            <section key={state} className="block hub__shelf" aria-labelledby={`hub-${state}`}>
              <div className="admin__tools">
                <div className="block__head">
                  <h2 id={`hub-${state}`}>
                    {c.states[state]} <span className="muted jm-num">{f.number(shelf.length)}</span>
                  </h2>
                  <p className="muted">{c.shelfText[state]}</p>
                </div>
                {manageable && able.length > 1 && (
                  <Button disabled={able.every((i) => chosen.has(i.id))} onClick={() => choose(able.slice(0, MOST - picked.filter((p) => !able.includes(p)).length).map((i) => i.id), true)}>
                    {c.all(able.length)}
                  </Button>
                )}
              </div>
              <Table
                label={c.states[state]}
                rows={shelf.slice(0, most)}
                rowKey={(i) => i.id}
                columns={columns}
                actions={(i) => (
                  <Button aria-label={`${c.open}: ${fullTitle(c, i, lang)}`} onClick={() => hubUi.set({ open: i.id })}>
                    {c.open}
                  </Button>
                )}
              />
              {shelf.length > most && <Button onClick={() => setShown({ ...shown, [state]: most + NEXT })}>{c.more(Math.min(NEXT, shelf.length - most))}</Button>}
            </section>
          );
        })
      )}
      {picked.length > 0 && <Bar around={around} picked={picked} full={full} onInstall={onInstall} />}
    </>
  );
}

/** What is chosen and what it takes, always in sight. */
function Bar({ around, picked, full, onInstall }: { around: Around; picked: readonly HubItem[]; full: boolean; onInstall(): void }) {
  const c = hubDict[useLang()];
  const f = useFormat();
  const { free, reserve } = around.hub.disk;
  const sum = totalOf(picked, around.packages);
  const short = sum.need > 0 && sum.need + reserve > free;
  return (
    <section className="hub__bar" aria-label={c.chosen(picked.length)}>
      <div role="status">
        <b>{c.chosen(picked.length)}</b>
        <p className="muted jm-num">
          {sum.need ? c.total(f.bytes(sum.download), f.bytes(sum.need), f.bytes(free)) : c.totalNone(f.bytes(free))}
          {sum.unknown > 0 && `. ${c.unknown(sum.unknown)}`}
        </p>
        {short && <p className="hub__short">{c.noRoom(f.bytes(sum.need + reserve), f.bytes(free))}</p>}
        {full && <p className="muted">{c.tooMany(MOST)}</p>}
      </div>
      <div className="settings__buttons">
        <Button onClick={() => hubUi.set({ chosen: new Set() })}>{c.clear}</Button>
        <Button variant="primary" icon={Download} disabled={short} onClick={onInstall}>
          {picked.every((i) => i.state !== 'available') ? c.update : c.install}
        </Button>
      </div>
    </section>
  );
}
