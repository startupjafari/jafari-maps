import type { Overlay } from '@jafari/maps';
import { Button, Note } from '@jafari/maps-ui';
import { Box, Trash2, Undo2 } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { landDict } from '../../i18n/nano-land';
import { densify, distance, selfIntersects } from '../../lib/geo';
import { type PinSpec, useMapClick, useMapColors, useOverlay, usePins } from '../../map/controller';
import { LineProfile } from '../measure/LineProfile';
import type { Tone } from './land-jobs';
import { keep, LIMIT, placed, prism, readGlb } from './land-model';
import { change, leave } from './land-run';
import { LEAST, needOf, type Params, useLand } from './land-store';
import { WEIGHTS } from './land-math';
import './land.css';

export const TONES: Record<Tone | 'way' | 'line', string> = { seen: '#2b8a3e', free: '#2b8a3e', touched: '#f08c00', cut: '#e8590c', fill: '#1c7ed6', fits: '#2b8a3e', best: '#f59f00', steep: '#e03131', way: '#d6336c', line: '#868e96' };

/** A number that is counted with when it is whole: half of it typed changes nothing. */
export function Field({ label, value, min, max, step = 'any', empty = false, onChange }: { label: string; value: number | null; min: number; max: number; step?: number | 'any'; empty?: boolean; onChange(v: number | null): void }) {
  const [text, setText] = useState(value === null ? '' : String(+value.toFixed(2)));
  useEffect(() => setText((old) => (old !== '' && Number(old) === value ? old : value === null ? '' : String(+value.toFixed(2)))), [value]);
  const good = (s: string) => (s === '' ? empty : Number.isFinite(Number(s)) && Number(s) >= min && Number(s) <= max);
  return (
    <label className="land__field">
      <span>{label}</span>
      <input type="number" inputMode="decimal" min={min} max={max} step={step} value={text} aria-invalid={!good(text)} onChange={(e) => {
        setText(e.target.value);
        if (good(e.target.value)) onChange(e.target.value === '' ? null : Number(e.target.value));
      }} />
    </label>
  );
}

/** What is counted on the map: its points can be moved, its numbers changed, and it is counted again. Is there as long as the answer is. */
export default function LandView() {
  const { ask, points, names, params, painted, counting, model, lang } = useLand((s) => s);
  const d = landDict[lang];
  const colors = useMapColors();
  const file = useRef<HTMLInputElement>(null);
  const [bad, setBad] = useState(false);
  useEffect(() => leave, []);
  const need = ask ? needOf(ask) : 'one';
  const open = need === 'ring' || need === 'line' || need === 'area';
  const one = need === 'one' || !!model;

  useMapClick((e) => {
    if (!ask) return false;
    const at = e.lngLat;
    if (one) change({ points: [at], names: [] });
    else if (need === 'two') {
      if (points.length < 2) change({ points: [...points, at], names: [...names.slice(0, points.length)] });
      // The nearer end goes there.
      else {
        const k = distance(points[0]!, at) < distance(points[1]!, at) ? 0 : 1;
        change({ points: points.map((p, i) => (i === k ? at : p)), names: names.map((x, i) => (i === k ? null : x)) });
      }
    } else if (need === 'area' && names[0]) change({ points: [at], names: [] });
    else change({ points: [...points, at] });
    return true;
  });

  const ring = !model && (need === 'ring' || need === 'area') && points.length > 2;
  const outline = useMemo((): Overlay | null => {
    if (points.length < 2 || model || (need === 'two' && painted.lines.length)) return null;
    return { type: 'line', coordinates: densify(ring ? [...points, points[0]!] : [...points]), color: colors.measure, width: 3, order: 31, outline: { color: colors.casing, width: 1.5 } };
  }, [points, ring, model, need, painted, colors]);
  const plain = useMemo((): Overlay | null => (ring && ask?.do === 'size' && !selfIntersects(points) ? { type: 'fill', coordinates: [densify([...points, points[0]!])], color: colors.measure, opacity: 0.18, order: 12 } : null), [ring, ask, points, colors]);
  const areas = useMemo(
    () => [0, 1].map((k): Overlay | null => {
      const a = painted.areas[k];
      return a?.polygons.length ? { type: 'fill', coordinates: a.polygons, color: TONES[a.tone], opacity: k ? 0.5 : 0.38, order: 13 + k } : null;
    }),
    [painted],
  );
  const lines = useMemo(
    () => (['line', 'way'] as const).map((tone): Overlay | null => {
      const l = painted.lines.find((x) => x.tone === tone);
      return l ? { type: 'line', coordinates: tone === 'line' ? densify(l.line) : l.line, color: TONES[tone], width: tone === 'way' ? 5 : 3, order: tone === 'way' ? 30 : 29, outline: { color: '#ffffff', width: 1.5 } } : null;
    }),
    [painted],
  );
  const house = useMemo((): Overlay | null => {
    if (ask?.do !== 'house' || !points[0]) return null;
    if (model) return { type: 'solid', ...placed(model, points[0], params.turn, params.scale), color: '#e9ecef', colors: model.colors };
    return points.length > 2 && !selfIntersects(points) ? { type: 'solid', ...prism(points, params.height), color: '#f3d9b1' } : null;
  }, [ask, model, points, params]);
  useEffect(() => {
    if (ask?.do === 'house' && !model && points.length > 2) keep({ points: [...points], height: params.height });
  }, [ask, model, points, params]);
  useOverlay('nano-land-house', house);
  useOverlay('nano-land-outline', outline);
  useOverlay('nano-land-plain', plain);
  useOverlay('nano-land-first', areas[0]!);
  useOverlay('nano-land-second', areas[1]!);
  useOverlay('nano-land-line', lines[0]!);
  useOverlay('nano-land-way', lines[1]!);
  usePins(
    useMemo(
      (): PinSpec[] => [
        ...painted.spots.map((at, i): PinSpec => ({ key: `spot-${i}`, position: at, label: d.a.patch(i + 1), kind: 'pin', text: String(i + 1) })).reverse(),
        ...points.map((p, i): PinSpec => ({
          key: `land-${i}`, position: p, kind: 'vertex', label: names[i] || d.point(i + 1),
          onDragEnd: (to) => change({ points: points.with(i, to), names: names.map((x, k) => (k === i ? null : x)) }),
        })),
      ],
      [painted, points, names, d],
    ),
  );
  if (!ask) return null;

  const set = (p: Partial<Params>) => change({ params: p });
  const load = async (f: File | undefined) => {
    if (!f) return;
    setBad(false);
    try {
      if (f.size > LIMIT.bytes) throw new Error('too large');
      const m = readGlb(f.name, await f.arrayBuffer());
      change({ model: m, points: points.slice(0, 1), params: { turn: 0, scale: 1 } }, 0);
    } catch {
      setBad(true);
    }
  };
  const tones = [...painted.areas.filter((a) => a.polygons.length).map((a) => a.tone), ...painted.lines.map((l) => l.tone)];
  const ready = points.length >= (model ? 1 : LEAST[need]);
  const two = need === 'two' && points.length === 2 && (ask.do === 'profile' || (ask.do === 'link' && !!painted.lines.length));
  return (
    <div className="land" aria-busy={counting}>
      {!!tones.length && (
        <ul className="land__legend">
          {tones.map((x) => <li key={x}><span style={{ background: TONES[x] }} aria-hidden />{d.legend[x]}</li>)}
        </ul>
      )}
      {two && <LineProfile points={[...points]} length={distance(points[0]!, points[1]!)} />}
      {/* On a phone the map must be free while a plot is drawn. */}
      {ready && <div className="land__fields">
        {ask.do === 'view' && <Field label={d.ask.above} value={params.above} min={0} max={2000} onChange={(v) => set({ above: v! })} />}
        {(ask.do === 'mast' || ask.do === 'link') && (
          <>
            <Field label={d.ask.mast} value={params.above} min={0} max={2000} onChange={(v) => set({ above: v! })} />
            <Field label={d.ask.target} value={params.target} min={0} max={2000} onChange={(v) => set({ target: v! })} />
            <Field label={d.ask.mhz} value={params.mhz} min={1} max={300_000} empty onChange={(v) => set({ mhz: v })} />
          </>
        )}
        {(ask.do === 'view' || ask.do === 'mast') && <Field label={d.ask.km} value={params.km} min={0.3} max={50} onChange={(v) => set({ km: v! })} />}
        {ask.do === 'dig' && <Field label={d.ask.level} value={params.level} min={-500} max={9000} empty onChange={(v) => set({ level: v })} />}
        {ask.do === 'slopes' && <Field label={d.ask.than} value={params.than * 100} min={0.5} max={500} onChange={(v) => set({ than: v! / 100 })} />}
        {ask.do === 'house' && !model && <Field label={d.ask.height} value={params.height} min={1} max={1000} onChange={(v) => set({ height: v! })} />}
        {ask.do === 'house' && model && (
          <>
            <Field label={d.modelTurn} value={params.turn} min={-360} max={360} onChange={(v) => set({ turn: v! })} />
            <Field label={d.modelScale} value={params.scale} min={0.001} max={1000} onChange={(v) => set({ scale: v! })} />
          </>
        )}
      </div>}
      {ready && ask.do === 'trace' && (
        <fieldset className="land__weights">
          <legend>{d.weights.title}</legend>
          <div className="land__fields">
            {(Object.keys(WEIGHTS) as (keyof typeof WEIGHTS)[]).map((k) => (
              <Field key={k} label={`${d.weights[k]}, ${k === 'slope' ? '+' : '×'}`} value={params.weights[k]} min={k === 'slope' ? 0 : 0.1} max={1000} onChange={(v) => set({ weights: { ...params.weights, [k]: v! } })} />
            ))}
          </div>
          <p>{d.weights.about}</p>
        </fieldset>
      )}
      {ask.do === 'house' && (ready || !points.length) && (
        <>
          <input ref={file} type="file" accept=".glb,model/gltf-binary" hidden onChange={(e) => {
            void load(e.target.files?.[0]);
            e.target.value = '';
          }} />
          <Button variant="secondary" icon={Box} onClick={() => file.current?.click()}>{d.model3}</Button>
          {bad && <Note tone="warning">{d.modelBad}</Note>}
        </>
      )}
      {!!points.length && (open || need === 'two') && (
        <div className="land__do">
          {points.length > 1 && open && !model && <Button variant="secondary" icon={Undo2} onClick={() => change({ points: points.slice(0, -1) })}>{d.undo}</Button>}
          <Button variant="secondary" icon={Trash2} onClick={() => {
            if (ask.do === 'house') keep(null);
            change({ points: [], names: [], model: null }, 0);
          }}>{ask.do === 'house' ? d.forget : d.clear}</Button>
        </div>
      )}
      <p className="land__state" role="status">{counting && points.length >= LEAST[need] ? d.counting : ''}</p>
    </div>
  );
}
