import { Button } from '@jafari/maps-ui';
import { Settings2 } from 'lucide-react';
import { useLang, useT } from '../../i18n';
import { nameOf } from '../../lib/catalog';
import { exact, relative } from '../../lib/freshness';
import { useFormat } from '../../lib/format';
import { go } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import { StatusTag } from '../layers/Fresh';
import { NoSources } from './Feed';
import { LEVELS, type Summary } from './model';
import { KIND_ICONS, Trouble, useRuleText } from './parts';
import { type Poll, useServerNow, useWords } from './store';

/** Where the events come from, how old that is, and how the level is found. */
export function Sources({ summary }: { summary: Poll<Summary> }) {
  const w = useWords();
  const c = w.sources;
  const t = useT();
  const lang = useLang();
  const f = useFormat();
  const now = useServerNow();
  const admin = useSession((s) => isAdmin(s.user));
  const ruleText = useRuleText();
  if (!summary.data) return summary.error ? <Failure error={summary.error} retry={summary.reload} /> : <ListSkeleton rows={4} />;
  const list = summary.data.sources;
  if (!list.length) return <NoSources some={false} />;
  return (
    <>
      <Trouble poll={summary} />
      <ul aria-label={w.tabs.sources}>
        {list.map((s) => {
          const [Icon] = KIND_ICONS[s.kind];
          const times = [s.observed !== null && c.observed(`${exact(s.observed, lang)} (${relative(s.observed, t, lang, now)})`), s.fetched !== null && c.fetched(relative(s.fetched, t, lang, now))].filter(Boolean);
          return (
            <li key={s.id} className="section command__source">
              <h3>
                <Icon size={20} aria-hidden />
                {nameOf(s.names, lang, s.id)}
              </h3>
              <p className="command__meta">
                <StatusTag status={s.status} />
                {!s.enabled && <span>{c.off}</span>}
              </p>
              <p className="small">{times.length ? `${times.join(', ')}.` : c.never}</p>
              {s.loaded && (
                <p className="small jm-num">
                  {c.counts}: {[...LEVELS].reverse().map((l) => `${w.levels[l].toLocaleLowerCase(lang)} ${f.number(s.counts[l])}`).join(', ')}
                </p>
              )}
              {s.rule && (
                <p className="muted small">
                  {c.how}: {ruleText(s.rule)}
                </p>
              )}
              <p className="muted small wrap">{[s.attribution, s.license && `${c.license}: ${s.license}`].filter(Boolean).join('. ')}</p>
              {admin && (
                <Button icon={Settings2} aria-label={`${c.setUp}: ${nameOf(s.names, lang, s.id)}`} onClick={() => go({ admin: 'sources', source: s.id })}>
                  {c.setUp}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      <p className="pad muted small">{w.rule}</p>
    </>
  );
}
