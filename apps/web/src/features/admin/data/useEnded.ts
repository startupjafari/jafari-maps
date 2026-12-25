import { useEffect, useRef } from 'react';
import { isLive, type Job } from '../../../lib/datacenter';

/** Tells of jobs that have ended since the last answer; what had ended before the page was opened is not news. */
export function useEnded(jobs: readonly Job[] | undefined, tell: (ended: Job[]) => void) {
  const before = useRef<Map<string, Job> | null>(null);
  const fn = useRef(tell);
  fn.current = tell;
  useEffect(() => {
    if (!jobs) return;
    const was = before.current;
    before.current = new Map(jobs.map((j) => [j.id, j]));
    if (!was) return;
    const ended = jobs.filter((j) => {
      const old = was.get(j.id);
      return (old ? isLive(old) || old.state === 'paused' : true) && ['done', 'failed', 'cancelled'].includes(j.state);
    });
    if (ended.length) fn.current(ended);
  }, [jobs]);
}
