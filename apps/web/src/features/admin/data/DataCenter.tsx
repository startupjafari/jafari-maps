import { Note, Skeleton, toast } from '@jafari/maps-ui';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { picturesDict } from '../../../i18n/pictures';
import { type DataStatus, getHistory, getJobs, getPackages, getPictures, getUpdates, getUploads, isLive, type Job, startJob } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { anyName, getSources, isRaster } from '../../../lib/sources';
import { useWorld } from '../../../lib/world';
import { Failure } from '../../search/SearchSheet';
import { Countries } from '../../world/Countries';
import { TableSkeleton } from '../Table';
import { History } from './History';
import { jobPart, Jobs } from './Jobs';
import { Layers } from './Layers';
import { Packages } from './Packages';
import { jobName, pictureProblem, problem } from './parts';
import { Pictures } from './Pictures';
import { PreviewDialog } from './PreviewDialog';
import { Repository } from './Repository';
import { Trust } from './Trust';
import { useFinished } from './uploads';
import { type Live, useLive } from './useLive';
import { Versions } from './Versions';

/** Someone else may start a job too, so the list is looked at even when it is quiet. */
const pace = (jobs: Job[] | undefined) => (jobs?.some(isLive) ? 1000 : 15_000);

export function DataCenter({ status }: { status: Live<DataStatus> & { data: DataStatus } }) {
  const t = useT();
  const d = t.admin.center;
  const lang = useLang();
  const u = t.admin.updates;
  const c = picturesDict[lang];
  const packages = useLive(getPackages);
  const pictures = useLive(getPictures);
  const layers = useLive(getSources);
  const updates = useLive(getUpdates);
  const history = useLive(getHistory);
  const [preview, setPreview] = useState<string | null>(null);
  const uploads = useLive(getUploads);
  const jobs = useLive(getJobs, pace);
  const s = status.data;
  const info = useWorld();
  /** History and the repository speak of ids: here is what they are called. */
  const name = (id: string) => {
    const set = s.datasets.find((x) => x.id === id);
    return anyName(layers.data?.find((x) => x.definition.id === id)?.definition.names ?? set?.names, lang, id);
  };

  const refresh = useCallback(async () => {
    await Promise.all([status, packages, pictures, uploads, layers, updates, history].map((x) => x.reload()));
  }, [status.reload, packages.reload, pictures.reload, uploads.reload, layers.reload, updates.reload, history.reload]);

  // A finished upload is a new package.
  const finished = useFinished();
  const counted = useRef(finished);
  useEffect(() => {
    if (counted.current === finished) return;
    counted.current = finished;
    void refresh();
  }, [finished, refresh]);

  // A job that has just ended changes what is on the disk, and the person may be reading another part of the page.
  const before = useRef<Map<string, Job> | null>(null);
  useEffect(() => {
    if (!jobs.data) return;
    const was = before.current;
    before.current = new Map(jobs.data.map((j) => [j.id, j]));
    if (!was) return;
    const ended = jobs.data.filter((j) => {
      const old = was.get(j.id);
      return (old ? isLive(old) || old.state === 'paused' : true) && ['done', 'failed', 'cancelled'].includes(j.state);
    });
    for (const j of ended)
      if (j.state === 'done') toast({ install: d.doneInstall, pictures: c.done, verify: d.doneVerify, export: d.doneExport, download: u.doneDownload }[j.kind](j.target));
      else if (j.state === 'failed') toast(`${d.failedJob(j.target)}. ${j.kind === 'pictures' ? pictureProblem(t, lang, j.error) : problem(t, j.error)}`, { tone: 'error' });
    if (ended.length) void refresh();
  }, [jobs.data]);

  const begun = () => {
    toast(d.started);
    void jobs.reload();
  };
  const now = jobs.data?.find((j) => j.state === 'running') ?? jobs.data?.find(isLive);
  const stale = status.error ?? jobs.error ?? packages.error;
  return (
    <>
      <Summary status={s} now={now} />
      {stale && (
        <div role="status">
          <Note tone="warning">{stale.code === 'offline' ? d.stale : explain(stale).title}</Note>
        </div>
      )}
      <section className="block" aria-labelledby="dc-updates">
        <h2 id="dc-updates">{u.available}</h2>
        {updates.data ? (
          <Repository updates={updates.data} mode={s.mode} name={name} jobs={jobs.data ?? []} onCheck={updates.reload} onJob={begun} onPreview={setPreview} />
        ) : updates.error ? (
          <Failure error={updates.error} retry={() => void updates.reload()} />
        ) : (
          <TableSkeleton />
        )}
      </section>
      <section className="block" aria-labelledby="dc-datasets">
        <h2 id="dc-datasets">{d.datasets}</h2>
        <Versions
          list={s.datasets}
          onChange={refresh}
          onJob={begun}
          onVerify={async (v) => {
            try {
              await startJob({ kind: 'verify', dataset: v.id, version: v.version });
              begun();
            } catch (e) {
              toast(explain(e).title, { tone: 'error' });
            }
          }}
        />
      </section>
      {info && (
        <section className="block" aria-labelledby="dc-world">
          <h2 id="dc-world">{t.world.countries}</h2>
          <Countries info={info} />
        </section>
      )}
      <section className="block" aria-labelledby="dc-layers">
        <h2 id="dc-layers">{u.layers}</h2>
        {layers.data ? <Layers list={layers.data} /> : layers.error ? <Failure error={layers.error} retry={() => void layers.reload()} /> : <TableSkeleton />}
      </section>
      <section className="block" aria-labelledby="dc-packages">
        <h2 id="dc-packages">{d.packages}</h2>
        {packages.data ? (
          <Packages packages={packages.data} uploads={uploads.data ?? []} taken={pictures.data?.map((p) => p.file) ?? []} installed={s.datasets} free={s.disk.free} onChange={refresh} onPreview={setPreview} />
        ) : packages.error ? (
          <Failure error={packages.error} retry={() => void packages.reload()} />
        ) : (
          <TableSkeleton />
        )}
      </section>
      {/* An older server does not know them. */}
      {!(pictures.error?.status === 404 && !pictures.data) && (
        <section className="block" aria-labelledby="dc-pictures">
          <h2 id="dc-pictures">{c.title}</h2>
          {pictures.data ? (
            <Pictures files={pictures.data} free={s.disk.free} name={name} onChange={refresh} onJob={begun} />
          ) : pictures.error ? (
            <Failure error={pictures.error} retry={() => void pictures.reload()} />
          ) : (
            <TableSkeleton />
          )}
        </section>
      )}
      <section className="block" aria-labelledby="dc-jobs">
        <h2 id="dc-jobs">{d.jobs}</h2>
        {jobs.data ? (
          <Jobs jobs={[...jobs.data].sort((a, b) => Date.parse(b.created) - Date.parse(a.created))} onChange={jobs.reload} />
        ) : jobs.error ? (
          <Failure error={jobs.error} retry={() => void jobs.reload()} />
        ) : (
          <TableSkeleton />
        )}
      </section>
      <section className="block" aria-labelledby="dc-history">
        <h2 id="dc-history">{u.history}</h2>
        {history.data ? <History list={history.data} name={name} /> : history.error ? <Failure error={history.error} retry={() => void history.reload()} /> : <TableSkeleton />}
      </section>
      <section className="block" aria-labelledby="dc-trust">
        <h2 id="dc-trust">{u.trust}</h2>
        <Trust keys={s.trusted_keys} onChange={refresh} />
      </section>
      {preview && (
        <PreviewDialog
          file={preview}
          tiles={(id) => !!layers.data?.some((x) => x.definition.id === id && isRaster(x))}
          onClose={() => setPreview(null)}
          onStarted={() => {
            setPreview(null);
            begun();
          }}
        />
      )}
    </>
  );
}

function Summary({ status: s, now }: { status: DataStatus; now: Job | undefined }) {
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  const d = t.admin.center;
  const { total, free } = s.disk;
  const used = total > 0 ? (total - free) / total : 0;
  const text = d.free(f.bytes(free), f.bytes(total));
  return (
    <dl className="summary">
      <div>
        <dt>{d.disk}</dt>
        <dd>
          <b className="jm-num">{text}</b>
          <span className="meter" role="meter" aria-label={d.disk} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(used * 100)} aria-valuetext={text} data-tight={used > 0.9 || undefined}>
            <i style={{ width: `${used * 100}%` }} />
          </span>
        </dd>
      </div>
      <div>
        <dt>{d.now}</dt>
        <dd>
          <b>{now ? `${jobName(t, lang, now.kind)}: ${now.target}` : d.idle}</b>
          {now && <span className="muted jm-num">{`${d.state[now.state]}, ${Math.round(jobPart(now) * 100)}\u00A0%`}</span>}
        </dd>
      </div>
      <div>
        <dt>{t.mode.title}</dt>
        <dd>
          <b>{t.mode[s.mode] ?? s.mode}</b>
          <span className="muted">{t.mode[`${s.mode}Text`]}</span>
        </dd>
      </div>
      <div>
        <dt>{d.trusted}</dt>
        <dd>
          {s.trusted_keys.length ? (
            s.trusted_keys.map((k) => (
              <span key={k.fingerprint} data-tip={`${d.fingerprint}: ${k.fingerprint}`}>
                <b>{k.name}</b>
              </span>
            ))
          ) : (
            <>
              <b>{d.noTrusted}</b>
              <span className="muted">{d.noTrustedText}</span>
            </>
          )}
        </dd>
      </div>
    </dl>
  );
}

export const CenterSkeleton = () => (
  <div className="stack">
    <div className="summary" aria-hidden>
      {[0, 1, 2, 3].map((i) => (
        <div key={i} className="stack stack--tight">
          <Skeleton width="40%" />
          <Skeleton width="75%" height={16} />
        </div>
      ))}
    </div>
    <TableSkeleton />
  </div>
);
