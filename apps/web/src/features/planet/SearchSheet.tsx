import { Note, State } from '@jafari/maps-ui';
import { Crosshair, SearchX } from 'lucide-react';
import { useEffect } from 'react';
import { useLang, useT } from '../../i18n';
import { className } from '../../i18n/classes';
import { usePhone } from '../../lib/media';
import { useStore } from '../../lib/store';
import { Failure, ListSkeleton, RowBody } from '../search/SearchSheet';
import { Sheet } from '../Sheet';
import { useWords } from './body';
import { kindIcon } from './kinds';
import { field, type Row, useFound } from './search';
import { usePlace } from './words';

export default function SearchSheet({ onClose }: { onClose(): void }) {
  const t = useT();
  const c = useWords();
  const phone = usePhone();
  const { text, active } = useStore(field, (s) => s);
  const { rows, off, loading, error, reload } = useFound();
  const empty = text.trim().length < 2;
  useEffect(() => {
    if (active >= 0) document.getElementById(`option-${active}`)?.scrollIntoView({ block: 'nearest' });
  }, [active]);
  return (
    <Sheet id="search" title={t.search.title} onClose={onClose} focus={false} reversed snap={phone ? 'full' : 'half'}>
      <ul id="search-options" role="listbox" aria-label={t.search.results} className={phone ? 'list list--up' : 'list'} onPointerDown={(e) => e.preventDefault()}>
        {rows.map((r, i) => (
          <li
            key={r.key}
            id={`option-${i}`}
            role="option"
            aria-selected={i === active}
            className="row"
            data-active={i === active || undefined}
            onPointerMove={() => i !== active && field.set({ active: i })}
            onClick={() => {
              if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
              r.open();
            }}
          >
            <Body row={r} />
          </li>
        ))}
      </ul>
      {!rows.length && !empty && loading && <ListSkeleton rows={4} />}
      {error && <Failure error={error} retry={reload} />}
      <div role="status">
        {!rows.length && !empty && !loading && !error && <State icon={SearchX} title={off ? c.search.off : t.search.none} text={off ? c.search.offText : c.search.noneText} />}
      </div>
      {empty && (
        <div className="section">
          <p className="muted">{c.search.hint}</p>
          <ul className="examples">
            {c.search.examples.map((e) => (
              <li key={e}>
                <button type="button" className="cat" onPointerDown={(x) => x.preventDefault()} onClick={() => field.set({ text: e, active: -1 })}>
                  {e}
                </button>
              </li>
            ))}
          </ul>
          <Note>{c.search.iau}</Note>
        </div>
      )}
    </Sheet>
  );
}

function Body({ row: { hit, position } }: { row: Row }) {
  const c = useWords();
  const lang = useLang();
  const place = usePlace();
  if (!hit) return <RowBody icon={Crosshair} title={place(position)} text={c.search.place} />;
  return <RowBody icon={kindIcon(hit.class)} title={hit.name || className(hit.class, lang)} text={`${className(hit.class, lang)}, ${place(hit.position, 1)}`} />;
}
