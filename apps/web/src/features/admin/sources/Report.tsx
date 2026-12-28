import { Note } from '@jafari/maps-ui';
import { useLang, useT } from '../../../i18n';
import { useFormat } from '../../../lib/format';
import { anyName, pointOf, type TestReport } from '../../../lib/sources';
import { droppedText, sourceProblem } from './parts';

/** What a source answered just now; nothing of it is stored. */
export function Report({ report: r, tiles }: { report: TestReport; tiles: boolean }) {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const d = t.admin.sources;
  const dropped = droppedText(t, r.dropped, f.number);
  return (
    <div className="stack">
      <Note tone={r.ok ? 'info' : 'warning'}>
        <b>{r.ok ? d.testOk : d.testFailed}</b>
        {!r.ok && <span className="cap">{sourceProblem(t, r.error)}</span>}
        {(r.ok || r.bytes > 0) && (
          <span className="cap jm-num">
            {d.testFacts(f.number(r.millis), f.bytes(r.bytes), r.read, tiles)}
            {dropped && `. ${d.droppedTitle}: ${dropped}`}
          </span>
        )}
      </Note>
      {r.sample.length > 0 && (
        <div className="stack stack--tight">
          <h3 className="jm-field__label">{d.sample}</h3>
          <ul className="plain">
            {r.sample.slice(0, 5).map((o) => {
              const p = pointOf(o.geometry);
              const props = Object.entries(o.props ?? {}).slice(0, 4);
              return (
                <li key={o.id} className="plain__stack">
                  <b>{anyName(o.names, lang, d.noName)}</b>
                  <span className="muted small jm-num">
                    {[p && `${p[1].toFixed(4)}, ${p[0].toFixed(4)}`, o.category, o.observed && f.date(o.observed * 1000, true), ...props.map(([k, v]) => `${k}: ${String(v)}`)]
                      .filter(Boolean)
                      .join(', ')}
                  </span>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </div>
  );
}
