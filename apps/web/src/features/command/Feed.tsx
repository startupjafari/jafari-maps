import { Button, IconButton, Note, Segmented, Select, State } from '@jafari/maps-ui';
import { CircleOff, Radio, SearchX, X } from 'lucide-react';
import { memo } from 'react';
import { useLang, useT } from '../../i18n';
import { nameOf } from '../../lib/catalog';
import { useFormat } from '../../lib/format';
import { exact, relative } from '../../lib/freshness';
import { go } from '../../lib/nav';
import { isAdmin, useSession } from '../../lib/session';
import { Failure, ListSkeleton } from '../search/SearchSheet';
import type { Paged } from './CommandCenter';
import { type Feed as FeedData, type Happening, KINDS, type Kind, LEVELS, type Level, NONE, type Summary, sum, totals } from './model';
import { KIND_ICONS, LevelTag, Rows, Trouble, useTitle } from './parts';
import { FILTER, openEvent, showEvent, PERIODS, type Period, type Poll, setFilter, useCommand, useServerNow, useWords } from './store';

interface Props {
  feed: Poll<FeedData>;
  summary: Poll<Summary>;
  pages: Paged;
  fresh: ReadonlySet<string>;
}

/** What has happened: numbers by kind and level, then the events, newest first. The map shows all of them. */
export function Feed({ feed, pages, summary, fresh }: Props) {
  const w = useWords();
  const t = useT();
  const s = summary.data;
  const filter = useCommand((x) => x.filter);
  const events = feed.data && pages.events;
  const now = useServerNow();
  const lang = useLang();
  const title = useTitle(s?.sources ?? []);
  if (!s) return summary.error ? <Failure error={summary.error} retry={summary.reload} /> : <ListSkeleton rows={8} />;
  if (!s.sources.some((x) => x.loaded)) return <NoSources some={s.sources.some((x) => x.enabled)} />;
  const counts = filter.kinds.length ? filter.kinds.map((k) => s.kinds[k] ?? NONE) : Object.values(s.kinds);
  const all = counts.reduce((n, c) => n + LEVELS.slice(LEVELS.indexOf(filter.level)).reduce((m, l) => m + c[l], 0), 0);
  return (
    <>
      <Trouble poll={feed.error ? feed : summary} />
      <div className="section command__filter">
        <div className="command__pair">
          <Select<Period> label={w.period} value={filter.period} options={(Object.keys(PERIODS) as Period[]).map((p) => ({ value: p, label: w.periods[p] }))} onChange={(period) => setFilter({ period })} />
          <Select<Level> label={w.level} value={filter.level} options={LEVELS.map((l) => ({ value: l, label: w.levelsFrom[l] }))} onChange={(level) => setFilter({ level })} />
        </div>
        <Segmented label={w.where} value={filter.where} options={(['all', 'view'] as const).map((v) => ({ value: v, label: w.wheres[v] }))} onChange={(where) => setFilter({ where })} />
        <Table summary={s} />
      </div>
      <div className="command__note">
        <p className="muted small">{w.rule}</p>
      </div>
      {!events ? (
        feed.error ? <Failure error={feed.error} retry={feed.reload} /> : <ListSkeleton rows={6} />
      ) : !events.length ? (
        <Empty summary={s} />
      ) : (
        <>
          <Rows label={w.tabs.feed} busy={feed.old}>
            {events.map((e) => (
              <Row key={e.id} event={e} title={title(e)} age={relative(e.at, t, lang, now)} fresh={fresh.has(e.id)} />
            ))}
          </Rows>
          {/* While the two answers are of different questions, their numbers do not go together. */}
          {pages.next && !feed.old && !summary.old && (
            <div className="pad stack">
              <p className="muted small hint">{w.shownOf(events.length, Math.max(all, events.length))}</p>
              {pages.failed && <p className="small" role="alert">{w.pageFailed}</p>}
              <Button block disabled={pages.loading} onClick={pages.more}>
                {t.app.more}
              </Button>
            </div>
          )}
        </>
      )}
    </>
  );
}

/** Hundreds of them: one is drawn again only when what it says has changed. */
const Row = memo(function Row({ event: e, title, age, fresh }: { event: Happening; title: string; age: string; fresh: boolean }) {
  const w = useWords();
  const lang = useLang();
  const [Icon] = KIND_ICONS[e.kind];
  const where = nameOf(e.names, lang, '');
  return (
    <li>
      <button type="button" className="row command__event" data-level={e.level} onClick={() => openEvent(e)}>
        <Icon size={20} aria-hidden />
        <span className="row__text">
          <span className="row__title row__title--wrap">
            {title} {fresh && <span className="command__new">{w.fresh}</span>}
          </span>
          {where && <span className="row__sub">{where}</span>}
          <span className="command__meta">
            <LevelTag level={e.level} />
            <span title={exact(e.at, lang)}>{age}</span>
          </span>
        </span>
      </button>
    </li>
  );
}, (a, b) => a.event.id === b.event.id && a.event.level === b.event.level && a.title === b.title && a.age === b.age && a.fresh === b.fresh);

/** Kinds down, levels across; a kind is a switch of the filter. */
function Table({ summary }: { summary: Summary }) {
  const w = useWords();
  const f = useFormat();
  const chosen = useCommand((s) => s.filter.kinds);
  // Also those with nothing: "no fires" and "nobody looks for fires" are different answers.
  const kinds = KINDS.filter((k) => summary.sources.some((s) => s.kind === k && s.loaded));
  const toggle = (k: Kind) => {
    const next = chosen.includes(k) ? chosen.filter((x) => x !== k) : [...chosen, k];
    setFilter({ kinds: next.length === kinds.length ? [] : next });
  };
  const levels = [...LEVELS].reverse();
  const all = totals(summary);
  return (
    <table className="command__table">
      <caption className="jm-sr">{w.table}</caption>
      <thead>
        <tr>
          <th scope="col">{w.kind}</th>
          {levels.map((l) => (
            <th key={l} scope="col">
              <span className="command__level" data-level={l}>
                {w.levels[l]}
              </span>
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {kinds.map((k) => {
          const [Icon] = KIND_ICONS[k];
          const c = summary.kinds[k] ?? NONE;
          return (
            <tr key={k} data-off={(chosen.length > 0 && !chosen.includes(k)) || undefined}>
              <th scope="row">
                <button type="button" aria-pressed={chosen.includes(k)} data-tip={w.onlyKind(w.kinds[k])} onClick={() => toggle(k)}>
                  <Icon size={18} aria-hidden />
                  {w.kinds[k]}
                </button>
              </th>
              {levels.map((l) => (
                <td key={l} className="jm-num" data-level={c[l] ? l : undefined}>
                  {f.number(c[l])}
                </td>
              ))}
            </tr>
          );
        })}
      </tbody>
      <tfoot className="jm-sr">
        <tr>
          <th scope="row">{w.total(sum(all))}</th>
          {levels.map((l) => (
            <td key={l}>{f.number(all[l])}</td>
          ))}
        </tr>
      </tfoot>
    </table>
  );
}

function Empty({ summary }: { summary: Summary }) {
  const w = useWords();
  const lang = useLang();
  const filter = useCommand((s) => s.filter);
  const asked = summary.sources.filter((s) => s.loaded && (!filter.kinds.length || filter.kinds.includes(s.kind)));
  const old = asked.filter((s) => s.status === 'stale' || s.status === 'unavailable').map((s) => nameOf(s.names, lang, s.id));
  const narrowed = filter.kinds.length > 0 || filter.level !== FILTER.level || filter.where !== FILTER.where;
  return (
    <State
      icon={SearchX}
      title={w.empty}
      text={[w.emptyText, old.length ? w.emptyOld(old.join(', ')) : ''].filter(Boolean).join(' ')}
      action={narrowed && <Button onClick={() => setFilter({ ...FILTER, period: filter.period })}>{w.reset}</Button>}
    />
  );
}

/** "Nothing happened" and "we do not know" are different answers. */
export function NoSources({ some }: { some: boolean }) {
  const w = useWords();
  const admin = useSession((s) => isAdmin(s.user));
  return (
    <>
      <State
        icon={some ? Radio : CircleOff}
        title={some ? w.noData : w.noSources}
        text={some ? w.noDataText : `${w.noSourcesText} ${admin ? w.noSourcesAdmin : w.noSourcesAsk}`}
        action={
          admin && (
            <Button variant="primary" icon={Radio} onClick={() => go({ admin: 'sources', source: null })}>
              {w.openSources}
            </Button>
          )
        }
      />
      {!some && (
        <Rows label={w.tabs.sources}>
          {w.offers.map(([id, what, who]) => {
            const text = (
              <span className="row__text">
                <span className="row__title">{what}</span>
                <span className="row__sub">{who}</span>
              </span>
            );
            return (
              <li key={id}>
                {admin ? (
                  <button type="button" className="row" onClick={() => go({ admin: 'sources', source: id })}>
                    {text}
                  </button>
                ) : (
                  <div className="row command__still">{text}</div>
                )}
              </li>
            );
          })}
        </Rows>
      )}
    </>
  );
}

/** Said aloud and shown until somebody has seen it. The place for it is there from the start: only a change in it is read out. */
export function Arrived({ events, sources, onClose }: { events: readonly Happening[]; sources: Summary['sources']; onClose(): void }) {
  const w = useWords();
  const lang = useLang();
  const title = useTitle(sources);
  const [first] = events;
  const where = first ? nameOf(first.names, lang, '') : '';
  return (
    <div className="command__arrived" role="status" aria-live="polite">
      {first && (
        <Note tone="warning">
          <p>
            {w.arrived([title(first), where].filter(Boolean).join(', '))} {events.length > 1 && w.arrivedMore(events.length - 1)}
          </p>
          <div className="command__arrived-do">
            <Button onClick={() => (showEvent(first), onClose())}>{w.show}</Button>
            <IconButton label={w.dismiss} icon={X} onClick={onClose} />
          </div>
        </Note>
      )}
    </div>
  );
}
