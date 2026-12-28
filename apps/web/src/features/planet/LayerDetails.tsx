import { Button, Note, Range } from '@jafari/maps-ui';
import { ArrowDown, ArrowUp, ChevronDown } from 'lucide-react';
import { useId } from 'react';
import { useLang } from '../../i18n';
import { useNav } from '../../lib/nav';
import { type BodyLayer, say } from './api';
import { opacityOf, useBody, useWords } from './body';
import { Legend } from './Legend';
import { SourceFact } from './Source';
import { lift, setOpacity } from './store';
import { useAmount, useDay } from './words';

/** One line until it is asked for. */
export function Fold({ label, open, onOpen, children }: { label: string; open: boolean; onOpen(): void; children: React.ReactNode }) {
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

/** What it is, how to read it and whose it is. */
export function Details({ layer: l, on }: { layer: BodyLayer; on: boolean }) {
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
