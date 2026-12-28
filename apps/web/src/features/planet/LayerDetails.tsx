import { Note, Range } from '@jafari/maps-ui';
import { useLang } from '../../i18n';
import { useNav } from '../../lib/nav';
import { type BodyLayer, say } from './api';
import { opacityOf, useWords } from './body';
import { Line } from './Landing';
import { Legend } from './Legend';
import { More } from './More';
import { SourceFact } from './Source';
import { setOpacity } from './store';
import { useAmount, useDay } from './words';

/** Numbers that are easily taken for something else: a caveat stands right beside them. */
const MISREAD = new Set(['ice', 'hydrogen', 'temperature']);
export const isMisread = (l: BodyLayer) => MISREAD.has(l.group) && !!l.caveat;

/** What it is, how to read it and whose it is; how it was made is one press deeper. */
export function Details({ layer: l, on }: { layer: BodyLayer; on: boolean }) {
  const c = useWords();
  const lang = useLang();
  const opacity = opacityOf(l, useNav((n) => n.bodyLayers));
  return (
    <>
      {say(l.description, lang) && <p className="muted small">{say(l.description, lang)}</p>}
      {isMisread(l) && <Note>{say(l.caveat, lang)}</Note>}
      {l.legend && (
        <div className="stack stack--tight">
          <h4>{c.layers.legend}</h4>
          <Legend layer={l} />
        </div>
      )}
      {on && <Range label={c.layers.opacity} value={opacity} min={0.1} max={1} step={0.1} text={`${Math.round(opacity * 100)}\u00A0%`} onChange={(v) => setOpacity(l.id, v)} />}
      <p className="muted small wrap">
        {c.source}: <SourceFact source={l.source} />
      </p>
      <More>
        <LayerOrigin layer={l} />
      </More>
    </>
  );
}

/** How a layer was made, how sharp it is and under which terms it is given. */
export function LayerOrigin({ layer: l }: { layer: BodyLayer }) {
  const c = useWords();
  const lang = useLang();
  const amount = useAmount();
  const day = useDay();
  const cover = typeof l.coverage === 'string' ? (c.coverage[l.coverage] ?? latitudes(l.coverage, c.coverage.beyond!)) : say(l.coverage, lang);
  return (
    <>
      {l.caveat && !isMisread(l) && <p className="small">{say(l.caveat, lang)}</p>}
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
