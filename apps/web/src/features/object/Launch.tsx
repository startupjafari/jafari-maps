import { Button } from '@jafari/maps-ui';
import { useEffect, useId, useState } from 'react';
import { useLang } from '../../i18n';
import { spaceDict, type SpaceDict } from '../../i18n/space';
import { type CatalogLayer, nameOf, type ThingCard, type ThingProp } from '../../lib/catalog';
import { go } from '../../lib/nav';
import { countdown, isExact, type Planned, plannedText } from '../../lib/planned';
import '../sky/sky.css';

/** Rows before "Show all". */
const FIRST = 3;
/** Only a launch that is confirmed has a clock. */
const CONFIRMED = 'go';

/** When it is launched, as exactly as it is known, and what else is planned at the same pad. */
export function Launch({ card, planned: p }: { card: ThingCard; planned: Planned }) {
  const lang = useLang();
  const c = spaceDict[lang];
  const clock = !p.over && isExact(p) && card.category?.id === CONFIRMED;
  const now = useSeconds(clock && p.at > Date.now());
  const within = p.precision && !isExact(p) ? (c.within as Record<string, string>)[p.precision] : null;
  return (
    <div className="sky-now launch">
      <div>
        <span className="muted small">{p.over ? c.was : c.launch}</span>
        <strong>{plannedText(p, c, lang)}</strong>
        {within && <span className="muted small">{within}</span>}
        {/* Of a rough time only its end could be over, and that is not in the data. */}
        {!p.over && isExact(p) && p.at <= now && <span className="small">{c.passed}</span>}
      </div>
      {clock && p.at > now && (
        <div>
          <span className="muted small">{c.left}</span>
          <strong className="jm-num" role="timer">
            {countdown(p.at - now, c)}
          </strong>
        </div>
      )}
    </div>
  );
}

function useSeconds(on: boolean) {
  const [now, set] = useState(Date.now);
  useEffect(() => {
    if (!on) return;
    const timer = setInterval(() => set(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [on]);
  return now;
}

export function Beside({ card, layer }: { card: ThingCard; layer: CatalogLayer | undefined }) {
  const lang = useLang();
  const c = spaceDict[lang];
  const id = useId();
  const [all, showAll] = useState(false);
  // What is to come first; what is over begins with the last one.
  const list = [...card.beside.filter((x) => !x.planned.over), ...card.beside.filter((x) => x.planned.over).reverse()];
  if (!list.length || !card.source) return null;
  const source = card.source.id;
  return (
    <section className="section" aria-labelledby={id}>
      <h3 id={id}>{c.beside}</h3>
      <ul className="beside">
        {list.slice(0, all ? undefined : FIRST).map((x) => (
          <li key={x.id}>
            <button type="button" onClick={() => go({ panel: 'thing', thing: { source, id: x.id } })}>
              <span>{nameOf(x.names, lang, x.id)}</span>
              <span className="muted small">{[plannedText(x.planned, c, lang), nameOf(layer?.categories.find((k) => k.id === x.category)?.names ?? {}, lang, '')].filter(Boolean).join(', ')}</span>
            </button>
          </li>
        ))}
      </ul>
      {!all && list.length > FIRST && (
        <Button variant="secondary" className="beside__all" onClick={() => showAll(true)}>
          {c.all(list.length)}
        </Button>
      )}
    </section>
  );
}

/** The source has a few fixed words for the purpose; names stay as they are. */
export const inWords = (props: readonly ThingProp[], c: SpaceDict): ThingProp[] =>
  props.map((p) => {
    const said = p.id === 'purpose' && typeof p.value === 'string' && Object.hasOwn(c.purposes, p.value) ? c.purposes[p.value] : undefined;
    return said ? { ...p, texts: { kk: said, ru: said, en: said } } : p;
  });
