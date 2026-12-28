import { Button, IconButton, Note, Range, State } from '@jafari/maps-ui';
import { ArrowDown, ArrowUp, ChevronDown, SearchX } from 'lucide-react';
import { useId, useState } from 'react';
import { useLang } from '../../i18n';
import { useNav } from '../../lib/nav';
import { Choice } from '../Choice';
import { Sheet } from '../Sheet';
import { type BodyLayer, GROUPS, say } from './api';
import { baseOf, opacityOf, useBody, useWords } from './body';
import { groupIcon } from './groups';
import { Legend } from './Legend';
import { SourceFact } from './Source';
import { useSunShines } from './SunOnBody';
import { lift, MOST_LAYERS, putAway, putBase, putOn, setOpacity } from './store';
import { useAmount, useDay } from './words';

export default function LayersSheet({ onClose }: { onClose(): void }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const { layers } = useBody();
  const chosen = useNav((n) => n.bodyLayers);
  const [open, setOpen] = useState<string | null>(null);
  const bases = layers.filter((l) => l.base);
  const base = baseOf(layers, chosen);
  const over = layers.filter((l) => !l.base);
  const on = over.filter((l) => l.id in chosen).length;
  const { data } = useSunShines();
  const known: readonly string[] = GROUPS;
  const groups = [...GROUPS, ...new Set(over.map((l) => l.group).filter((g) => !known.includes(g)))].map((g) => [g, over.filter((l) => l.group === g)] as const).filter(([, list]) => list.length);
  return (
    <Sheet
      id="layers"
      title={c.modes.layers}
      onClose={onClose}
      footer={
        on > 0 && (
          <Button block onClick={() => over.forEach((l) => putAway(l.id))}>
            {c.layers.allOff(on)}
          </Button>
        )
      }
    >
      {!layers.length && <State icon={SearchX} title={c.layers.none} text={c.layers.noneText} />}
      {data && <p className="pad muted small">{c.time.even}</p>}
      {bases.length > 0 && (
        <section className="themes">
          <h3>{c.layers.base}</h3>
          <Choice
            rows
            label={c.layers.base}
            value={base?.id ?? null}
            onChange={(id) => putBase(bases.find((l) => l.id === id)!, layers)}
            items={bases.map((l) => ({ id: l.id, label: say(l.names, lang, l.id), hint: l.resolution_m ? c.layers.perPixel(amount(l.resolution_m, 'm')) : undefined, icon: groupIcon(l.group) }))}
          />
          {base && (
            <Fold label={c.layers.about(say(base.names, lang, base.id))} open={open === base.id} onOpen={() => setOpen(open === base.id ? null : base.id)}>
              <Details layer={base} on />
            </Fold>
          )}
        </section>
      )}
      {on >= MOST_LAYERS && (
        <div className="pad">
          <Note>{c.layers.most(MOST_LAYERS)}</Note>
        </div>
      )}
      {groups.map(([g, list]) => (
        <section key={g} className="themes">
          <h3>{c.groups[g] ?? g}</h3>
          <ul>
            {list.map((l) => (
              <Row key={l.id} layer={l} on={l.id in chosen} full={on >= MOST_LAYERS} open={open === l.id} onOpen={() => setOpen(open === l.id ? null : l.id)} />
            ))}
          </ul>
        </section>
      ))}
    </Sheet>
  );
}

function Fold({ label, open, onOpen, children }: { label: string; open: boolean; onOpen(): void; children: React.ReactNode }) {
  const id = useId();
  return (
    <>
      <button type="button" className="themes__fold" aria-expanded={open} aria-controls={open ? id : undefined} onClick={onOpen}>
        <span>{label}</span>
        <ChevronDown size={18} aria-hidden />
      </button>
      {open && (
        <div id={id} className="theme__more-body">
          {children}
        </div>
      )}
    </>
  );
}

function Row({ layer: l, on, full, open, onOpen }: { layer: BodyLayer; on: boolean; full: boolean; open: boolean; onOpen(): void }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const id = useId();
  const Icon = groupIcon(l.group);
  const name = say(l.names, lang, l.id);
  return (
    <li className="theme" data-on={on || undefined}>
      <div className="theme__head">
        <button type="button" role="switch" className="theme__switch" aria-checked={on} aria-labelledby={id} aria-describedby={`${id}-n`} disabled={!on && full} onClick={() => (on ? putAway(l.id) : putOn(l))}>
          <span className="theme__icon">
            <Icon size={20} aria-hidden />
          </span>
          <span className="theme__text">
            <span id={id} className="theme__name">
              {name}
            </span>
            <span id={`${id}-n`} className="theme__sub">
              {!!l.resolution_m && <span className="jm-num">{c.layers.perPixel(amount(l.resolution_m, 'm'))}</span>}
              {l.caveat && <span>{c.layers.readNote}</span>}
            </span>
          </span>
          <span className="jm-switch__track" aria-hidden />
        </button>
        <IconButton label={c.layers.about(name)} icon={ChevronDown} size={18} className="theme__more" aria-expanded={open} aria-controls={open ? `${id}-more` : undefined} onClick={onOpen} />
      </div>
      {open && (
        <div id={`${id}-more`} className="theme__more-body">
          <Details layer={l} on={on} />
        </div>
      )}
    </li>
  );
}

/** What it is, how to read it and whose it is. */
function Details({ layer: l, on }: { layer: BodyLayer; on: boolean }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const day = useDay();
  const chosen = useNav((n) => n.bodyLayers);
  const opacity = opacityOf(l, chosen);
  const { layers } = useBody();
  const order = Object.keys(chosen).filter((id) => layers.some((x) => x.id === id && !x.base));
  const at = order.indexOf(l.id);
  const cover = typeof l.coverage === 'string' ? (c.coverage[l.coverage] ?? latitudes(l.coverage, c.coverage.beyond!)) : say(l.coverage, lang);
  return (
    <>
      {l.caveat && <Note tone="warning">{say(l.caveat, lang)}</Note>}
      {say(l.description, lang) && <p className="small">{say(l.description, lang)}</p>}
      {l.legend && (
        <div className="stack stack--tight">
          <h4>{c.layers.legend}</h4>
          <Legend layer={l} />
        </div>
      )}
      {on && !l.base && (
        <>
          <Range label={c.layers.opacity} value={opacity} min={0.1} max={1} step={0.05} text={`${Math.round(opacity * 100)}\u00A0%`} onChange={(v) => setOpacity(l.id, v)} />
          {order.length > 1 && (
            <div className="tiles">
              <Button icon={ArrowUp} disabled={at === order.length - 1} onClick={() => lift(order, l.id, 1)}>
                {c.layers.higher}
              </Button>
              <Button icon={ArrowDown} disabled={at === 0} onClick={() => lift(order, l.id, -1)}>
                {c.layers.lower}
              </Button>
            </div>
          )}
        </>
      )}
      <dl className="facts facts--flush">
        <Line label={c.layers.resolution}>{l.resolution_m ? c.layers.perPixel(amount(l.resolution_m, 'm')) : c.noData}</Line>
        <Line label={c.layers.coverage}>{cover || c.noData}</Line>
        <Line label={c.layers.acquired}>{l.acquired?.filter(Boolean).map(day).join(' – ') || c.noData}</Line>
        <Line label={c.layers.published}>{l.published ? day(l.published) : c.noData}</Line>
        {say(l.processing, lang) && <Line label={c.layers.processing}>{say(l.processing, lang)}</Line>}
        <Line label={c.source}>
          <SourceFact source={l.source} full />
        </Line>
      </dl>
    </>
  );
}
/** "|lat|>=65" in words. */
const latitudes = (s: string, beyond: string) => {
  const m = /^\|lat\|\s*>=?\s*(\d+(?:\.\d+)?)$/.exec(s);
  return m ? beyond.replace('%', m[1]!) : s;
};

const Line = ({ label, children }: { label: string; children: React.ReactNode }) => (
  <div className="fact">
    <dt>{label}</dt>
    <dd>{children}</dd>
  </div>
);
