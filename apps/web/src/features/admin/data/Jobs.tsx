import { Button, IconButton, toast } from '@jafari/maps-ui';
import { Pause, Play, RotateCw, X } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../../i18n';
import { isLive, type Job, steerJob } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { useFormat } from '../../../lib/format';
import { jobName, pictureProblem, problem } from './parts';
import { Progress } from './Progress';

const TONE = { queued: 'quiet', running: 'normal', paused: 'warning', done: 'success', failed: 'danger', cancelled: 'quiet' } as const;

export const jobPart = (j: Job) => (j.state === 'done' ? 1 : j.total > 0 ? j.done / j.total : 0);

interface Props {
  jobs: readonly Job[];
  onChange(): Promise<void>;
  /** What the job is about, when there is a better word than its file. */
  name?(j: Job): string;
  /** For a job that did not end well: how to do it once more, if it can be. */
  again?(j: Job): { label: string; run(): Promise<void> } | null;
}
export function Jobs({ jobs, onChange, name, again }: Props) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.center;
  const [busy, setBusy] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  if (!jobs.length) return <p className="muted empty">{d.noJobs}</p>;
  const steer = async (j: Job, what: 'pause' | 'resume' | 'cancel') => {
    setBusy(j.id);
    try {
      await steerJob(j.id, what);
    } catch (e) {
      toast(explain(e).title, { tone: 'error' });
    }
    await onChange();
    setBusy(null);
  };
  return (
    <>
      <ul>
        {jobs.slice(0, all ? undefined : 5).map((j) => {
          const part = jobPart(j);
          const label = `${jobName(t, lang, j.kind)}: ${name?.(j) ?? j.target}`;
          const more = j.state === 'failed' || j.state === 'cancelled' ? again?.(j) : null;
          return (
            <Progress
              key={j.id}
              title={label}
              value={part}
              tone={TONE[j.state]}
              valueText={`${d.state[j.state]}, ${Math.round(part * 100)}%`}
              text={
                <>
                  {d.state[j.state]}
                  {(j.state === 'running' || j.state === 'paused') && <span className="jm-num">{`, ${Math.round(part * 100)}\u00A0%`}</span>}
                  <span className="jm-num">{`, ${f.date(j.created, true)}`}</span>
                  {j.state === 'failed' && <span className="line danger">{j.kind === 'pictures' ? pictureProblem(t, lang, j.error) : problem(t, j.error)}</span>}
                </>
              }
            >
              {isLive(j) && j.kind !== 'verify' && <IconButton label={`${d.pause}: ${label}`} icon={Pause} disabled={busy === j.id} onClick={() => void steer(j, 'pause')} />}
              {j.state === 'paused' && <IconButton label={`${d.resume}: ${label}`} icon={Play} disabled={busy === j.id} onClick={() => void steer(j, 'resume')} />}
              {more && (
                <IconButton
                  label={`${more.label}: ${label}`}
                  icon={RotateCw}
                  disabled={busy === j.id}
                  onClick={async () => {
                    setBusy(j.id);
                    await more.run();
                    setBusy(null);
                  }}
                />
              )}
              {(isLive(j) || j.state === 'paused') && <IconButton label={`${d.cancel}: ${label}`} icon={X} disabled={busy === j.id} onClick={() => void steer(j, 'cancel')} />}
            </Progress>
          );
        })}
      </ul>
      {!all && jobs.length > 5 && <Button onClick={() => setAll(true)}>{t.app.more}</Button>}
    </>
  );
}
