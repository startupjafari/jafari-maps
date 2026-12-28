import { useLang } from '../../i18n';
import { num } from '../../i18n/plural';
import { unitName } from '../../i18n/units';
import { type BodyLayer, say } from './api';
import { useWords } from './body';

const minus = (s: string) => s.replace('-', '\u2212');

/** What the colours of a layer mean. `short`: over the map, where a long list of kinds would cover it. */
export function Legend({ layer: l, short }: { layer: BodyLayer; short?: boolean }) {
  const lang = useLang();
  const c = useWords();
  const key = l.legend;
  if (!key) return null;
  if (key.kind === 'ramp') {
    const [first, last] = [key.stops[0], key.stops.at(-1)];
    if (!first || !last || first[0] === last[0]) return null;
    const at = (v: number) => ((v - first[0]) / (last[0] - first[0])) * 100;
    const digits = Math.abs(last[0] - first[0]) < 5 ? 2 : Math.abs(last[0] - first[0]) < 50 ? 1 : 0;
    // Both ends and the middle: more numbers would run into each other in a narrow plate.
    const marks = [first[0], (first[0] + last[0]) / 2, last[0]];
    return (
      <div className="ramp" role="img" aria-label={`${c.layers.legend}: ${minus(num(lang, first[0], digits))} … ${minus(num(lang, last[0], digits))} ${unitName(key.unit, lang)}`}>
        <i style={{ background: `linear-gradient(to right, ${key.stops.map(([v, color]) => `${color} ${at(v).toFixed(2)}%`).join(', ')})` }} />
        <span className="jm-num">
          {marks.map((v, i) => (
            <b key={i}>{minus(num(lang, v, digits))}{i === 2 && `\u00A0${unitName(key.unit, lang)}`}</b>
          ))}
        </span>
      </div>
    );
  }
  const items = short ? key.items.slice(0, 6) : key.items;
  return (
    <>
      <ul className={short ? 'legend legend--columns' : 'legend'} aria-label={c.layers.legend}>
        {items.map((e, i) => (
          <li key={i}>
            <i style={{ background: e.color }} aria-hidden />
            {say(e.names, lang, '—')}
          </li>
        ))}
      </ul>
      {items.length < key.items.length && <p className="muted small">{c.layers.moreKinds(key.items.length - items.length)}</p>}
    </>
  );
}
