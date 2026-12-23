import { Note, Skeleton, toast } from '@jafari/maps-ui';
import { useCallback, useEffect, useRef } from 'react';
import { useT } from '../../../i18n';
import { type DataStatus, getJobs, getPackages, getUploads, isLive, type Job, startJob } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { Failure } from '../../search/SearchSheet';
import { TableSkeleton } from '../Table';
import { jobPart, Jobs } from './Jobs';
import { Packages } from './Packages';
import { problem } from './parts';
import { useFinished } from './uploads';
import { type Live, useLive } from './useLive';
import { Versions } from './Versions';

/** Someone else may start a job too, so the list is looked at even when it is quiet. */
const pace = (jobs: Job[] | undefined) => (jobs?.some(isLive) ? 1000 : 15_000);

export function DataCenter({ status }: { status: Live<DataStatus> & { data: DataStatus } }) {
  const t = useT();
  const d = t.admin.center;
  const packages = useLive(getPackages);
  const uploads = useLive(getUploads);
  const jobs = useLive(getJobs, pace);
  const s = status.data;

  const refresh = useCallback(async () => {
    await Promise.all([status.reload(), packages.reload(), uploads.reload()]);
  }, [status.reload, packages.reload, uploads.reload]);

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
      if (j.state === 'done') toast({ install: d.doneInstall, verify: d.doneVerify, export: d.doneExport }[j.kind](j.target));
      else if (j.state === 'failed') toast(`${d.failedJob(j.target)}. ${problem(t, j.error)}`, { tone: 'error' });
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
      <section className="block" aria-labelledby="dc-packages">
        <h2 id="dc-packages">{d.packages}</h2>
        {packages.data ? (
          <Packages packages={packages.data} uploads={uploads.data ?? []} installed={s.datasets} free={s.disk.free} onChange={refresh} onJob={begun} />
        ) : packages.error ? (
          <Failure error={packages.error} retry={() => void packages.reload()} />
        ) : (
          <TableSkeleton />
        )}
      </section>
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
    </>
  );
}

function Summary({ status: s, now }: { status: DataStatus; now: Job | undefined }) {
  const t = useT();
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
          <b>{now ? `${d.job[now.kind]}: ${now.target}` : d.idle}</b>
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
