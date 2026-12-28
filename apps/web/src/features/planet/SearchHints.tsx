import { Note } from '@jafari/maps-ui';
import { searchUi } from '../search/store';
import { useWords } from './body';

/** Under the empty field, where the Earth has its categories. */
export function SearchHints() {
  const c = useWords();
  return (
    <div className="section">
      <p className="muted">{c.search.hint}</p>
      <ul className="examples">
        {c.search.examples.map((e) => (
          <li key={e}>
            <button type="button" className="cat" onPointerDown={(x) => x.preventDefault()} onClick={() => searchUi.set({ text: e, active: -1, typing: true })}>
              {e}
            </button>
          </li>
        ))}
      </ul>
      <Note>{c.search.iau}</Note>
    </div>
  );
}
