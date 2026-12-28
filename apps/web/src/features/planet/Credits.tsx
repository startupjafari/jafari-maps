import { useCreditRoom } from '../../lib/media';
import { go } from '../../lib/nav';
import type { Source } from './api';
import { useBody, useShown, useWords } from './body';

/** Whose data is on the map now, each once. */
export function useSources(): Source[] {
  const { dataset } = useBody();
  const shown = useShown();
  const found = new Map<string, Source>();
  for (const { layer } of shown) found.set(layer.source.attribution ?? layer.source.product ?? layer.source.id, layer.source);
  for (const a of dataset.attribution ?? []) if (!found.has(a.text)) found.set(a.text, { id: a.text, attribution: a.text, url: a.url });
  return [...found.values()];
}

/** Without room for the names one link leads to all of them. */
export function Credits() {
  const c = useWords();
  const list = useSources().map((s) => ({ name: s.attribution ?? s.product ?? s.id, url: s.url }));
  // The names of the Earth are not here: their room is free as well.
  const room = useCreditRoom() + 30;
  if (!list.length) return null;
  if (list.reduce((n, s) => n + s.name.length + 2, 0) > room)
    return (
      <a href="#p=about" onClick={(e) => (e.preventDefault(), go({ panel: 'about' }))}>
        {c.sources(list.length)}
      </a>
    );
  return list.map((s, i) => (
    <span key={s.name}>
      {i > 0 && ', '}
      <a href={/^https?:/.test(s.url ?? '') ? s.url : undefined} target="_blank" rel="noopener noreferrer">
        {s.name}
      </a>
    </span>
  ));
}
