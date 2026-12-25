import { IconButton } from '@jafari/maps-ui';
import { RotateCw, X } from 'lucide-react';
import { useState } from 'react';
import { useLang, useT } from '../../i18n';
import { hubDict } from '../../i18n/hub';
import { isLive, type Job } from '../../lib/datacenter';
import { canInstall, failures, type HubItem } from '../../lib/hub';
import { cancelSource, hasFailed, isBusy, type SourceState } from '../../lib/sources';
import { Jobs } from '../admin/data/Jobs';
import { Progress } from '../admin/data/Progress';
import { nameOfSource, refused, sourceProblem } from '../admin/sources/parts';
import { hubUi, useHubUi } from './store';

interface Props {
  jobs: readonly Job[];
  items: readonly HubItem[];
  sources: readonly SourceState[];
  nameOf(j: Job): string;
  itemOf(file: string): HubItem | undefined;
  onJobs(): Promise<void>;
  onSources(): Promise<void>;
  onAgain(ids: readonly string[]): Promise<boolean>;
}

/** Jobs under way, and those that ended badly while what they were for is still to be installed. */
export function Running({ jobs, items, sources, nameOf, itemOf, onJobs, onSources, onAgain }: Props) {
  const t = useT();
  const lang = useLang();
  const c = hubDict[lang];
  const ordered = useHubUi((s) => s.ordered);
  const [busy, setBusy] = useState<string | null>(null);
  const sorted = [...jobs].sort((a, b) => Date.parse(b.created) - Date.parse(a.created));
  // In the order they are done: what runs now is on top.
  const going = [...jobs].reverse().filter((j) => isLive(j) || j.state === 'paused');
  // The last failure of each entry; a later success leaves nothing to install.
  const bad = new Map<string, Job>();
  for (const j of failures(sorted)) {
    const i = itemOf(j.target);
    if (!i || !canInstall(i)) continue;
    const old = bad.get(i.id);
    // Of one order the first link of the chain tells the reason: what is based on it could not go on.
    if (!old || (j.kind === 'download' && Date.parse(old.created) - Date.parse(j.created) < 2000)) bad.set(i.id, j);
  }
  const own = sources.filter((s) => ordered.includes(s.definition.id) && (isBusy(s) || hasFailed(s)));
  if (!going.length && !bad.size && !own.length) return null;
  return (
    <section className="block" aria-labelledby="hub-jobs">
      <div className="block__head">
        <h2 id="hub-jobs">{c.jobs}</h2>
        <p className="muted">{c.jobsText}</p>
      </div>
      {(going.length > 0 || bad.size > 0) && (
        <Jobs
          jobs={[...going, ...bad.values()]}
          onChange={onJobs}
          name={(j) => (itemOf(j.target) ? `${nameOf(j)}, ${j.target}` : j.target)}
          again={(j) => {
            const i = itemOf(j.target);
            return !i ? null : { label: c.retry, run: async () => void (await onAgain([i.id])) };
          }}
        />
      )}
      {own.length > 0 && (
        <ul>
          {own.map((s) => {
            const id = s.definition.id;
            const name = `${c.loading}: ${nameOfSource(s, lang)}`;
            const live = isBusy(s);
            const item = items.find((i) => i.id === `source:${id}`);
            const act = async (what: () => Promise<unknown>) => {
              setBusy(id);
              await what().catch(refused);
              await onSources();
              setBusy(null);
            };
            return (
              <Progress
                key={id}
                title={name}
                value={live ? null : 0}
                tone={live ? 'quiet' : 'danger'}
                valueText={live ? c.running : undefined}
                text={live ? (s.last_run!.state === 'queued' ? c.waiting : c.running) : <span className="danger">{sourceProblem(t, s.last_run!.error ?? s.last_run!.state)}</span>}
              >
                {live ? (
                  <IconButton label={`${c.stop}: ${name}`} icon={X} disabled={busy === id} onClick={() => void act(() => cancelSource(id))} />
                ) : (
                  <>
                    <IconButton label={`${c.retry}: ${name}`} icon={RotateCw} disabled={busy === id || !item || !canInstall(item)} onClick={() => void act(() => onAgain([`source:${id}`]))} />
                    <IconButton label={`${t.app.close}: ${name}`} icon={X} onClick={() => hubUi.set({ ordered: ordered.filter((x) => x !== id) })} />
                  </>
                )}
              </Progress>
            );
          })}
        </ul>
      )}
    </section>
  );
}
