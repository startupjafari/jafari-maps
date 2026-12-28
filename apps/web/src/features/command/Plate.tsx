import { IconButton } from '@jafari/maps-ui';
import { Bell, ChevronRight, EyeOff, Siren } from 'lucide-react';
import { useFormat } from '../../lib/format';
import { openCentre, toggleCentre, useNav } from '../../lib/nav';
import { useStore } from '../../lib/store';
import { Arrived } from './Feed';
import { LEVELS, type Level, NONE } from './model';
import { live, type Live, openTab, setFilter, useCommand, useWords } from './store';
import './command.css';

/** The situation centre on the map: how much of what, and the way to the rest. */
export function Plate() {
  const now = useStore(live, (s) => s.now);
  return now && <Shown {...now} />;
}

function Shown({ summary, open, news, seen }: Live) {
  const w = useWords();
  const f = useFormat();
  const sheet = useNav((n) => n.panel === 'command');
  const { period, level, kinds } = useCommand((s) => s.filter);
  const s = summary.data;
  const loaded = s?.sources.some((x) => x.loaded);
  const count = (l: Level) => (s ? (kinds.length ? kinds.map((k) => s.kinds[k] ?? NONE) : Object.values(s.kinds)).reduce((n, c) => n + c[l], 0) : 0);
  const said = <Arrived events={news} sources={s?.sources ?? []} onClose={seen} />;
  // The open sheet says all this itself; only news are said over it.
  if (sheet) return said;
  return (
    <>
      <section className="over command-plate" aria-label={w.title}>
        <div className="over__head">
          <button type="button" className="over__open" onClick={() => (openTab('feed'), openCentre())}>
            <Siren size={18} aria-hidden />
            <span>{w.title}</span>
            <ChevronRight size={16} aria-hidden />
          </button>
          <IconButton label={w.off} icon={EyeOff} onClick={toggleCentre} />
        </div>
        {loaded ? (
          <>
            <div className="command-plate__levels" role="group" aria-label={w.level}>
              {[...LEVELS].reverse().map((l) => (
                <button key={l} type="button" data-level={l} aria-pressed={l !== 'info' && level === l} data-tip={w.levelsFrom[l]} onClick={() => setFilter({ level: level === l ? 'info' : l })}>
                  <strong className="jm-num">{f.number(count(l))}</strong>
                  <span className="command__level">{w.levels[l]}</span>
                </button>
              ))}
            </div>
            <p className="muted small">
              {w.during[period]}. {summary.error ? w.stale : w.press}
            </p>
          </>
        ) : (
          <p className="muted small" role="status">
            {s ? w.noSources : summary.error ? w.stale : w.loading}
          </p>
        )}
        {open > 0 && (
          <button type="button" className="command-plate__alerts" onClick={() => (openTab('alerts'), openCentre())}>
            <Bell size={16} aria-hidden />
            {w.tabs.alerts}. {w.alerts.count(open)}
            <ChevronRight size={16} aria-hidden />
          </button>
        )}
      </section>
      {said}
    </>
  );
}
