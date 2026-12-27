import { type PointerEvent, useId, useLayoutEffect, useRef, useState } from 'react';
import './chart.css';

/** Numbers are given with their words: a chart only draws. */
export interface Bar {
  name: string;
  value: number;
  text: string;
}
export interface Line {
  name: string;
  points: readonly { x: number; y: number; at: string; text: string }[];
}
export type ChartData = { is: 'bars'; title: string; bars: readonly Bar[] } | { is: 'lines'; title: string; lines: readonly Line[]; tick(y: number): string };

/** Round numbers for the scale; a scale of bars always begins at nought. */
export function ticksOf(low: number, high: number, about = 4): number[] {
  if (!(high > low)) return [low];
  const raw = (high - low) / about;
  const ten = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((k) => k * ten).find((s) => s >= raw * 0.999) ?? 10 * ten;
  const out: number[] = [];
  for (let k = Math.ceil(low / step - 1e-9); k * step <= high + step * 1e-9; k++) out.push(+(k * step).toPrecision(12));
  return out;
}
/** The one series is the colour of the map; more of them have theirs, in this order. */
export const SERIES = 3;

export default function Chart({ data }: { data: ChartData }) {
  return (
    <figure className="chart">
      {data.title && <figcaption>{data.title}</figcaption>}
      {data.is === 'bars' ? <Bars bars={data.bars} /> : <Lines lines={data.lines} tick={data.tick} />}
    </figure>
  );
}

/** The value stands beside every bar, so there is neither a scale nor a hint. */
function Bars({ bars }: { bars: readonly Bar[] }) {
  const most = Math.max(0, ...bars.map((b) => b.value));
  const least = Math.min(0, ...bars.map((b) => b.value));
  const wide = most - least || 1;
  const zero = (-least / wide) * 100;
  return (
    <ul className="chart__bars">
      {bars.map((b, i) => {
        const long = (Math.abs(b.value) / wide) * 100;
        return (
          <li key={`${i} ${b.name}`}>
            <span className="chart__name">{b.name}</span>
            <span className="chart__value jm-num">{b.text}</span>
            <span className="chart__rail" aria-hidden>
              <i data-low={b.value < 0 || undefined} style={{ left: `${b.value < 0 ? zero - long : zero}%`, width: `max(${long}%, ${b.value ? 2 : 0}px)` }} />
            </span>
          </li>
        );
      })}
    </ul>
  );
}

const [HIGH, TOP, FOOT] = [190, 10, 24];
function Lines({ lines, tick }: { lines: readonly Line[]; tick(y: number): string }) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(320);
  const [on, setOn] = useState<number | null>(null);
  const id = useId();
  useLayoutEffect(() => {
    const el = box.current!;
    const seen = new ResizeObserver(() => setWidth(Math.max(200, el.clientWidth)));
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  const all = lines.flatMap((l) => l.points);
  const [x0, x1] = [Math.min(...all.map((p) => p.x)), Math.max(...all.map((p) => p.x))];
  let [y0, y1] = [Math.min(...all.map((p) => p.y)), Math.max(...all.map((p) => p.y))];
  // A line that hardly moves must not look like a mountain; one that begins near nought begins at it.
  if (y0 > 0 && y0 < y1 * 0.4) y0 = 0;
  const air = (y1 - y0 || Math.abs(y1) * 0.1 || 1) * 0.06;
  [y0, y1] = [y0 === 0 ? 0 : y0 - air, y1 + air];
  const ticks = ticksOf(y0, y1);
  const left = Math.max(...ticks.map((t) => tick(t).length)) * 6.6 + 10;
  const right = 12;
  const px = (x: number) => left + ((x - x0) / (x1 - x0 || 1)) * (width - left - right);
  const py = (y: number) => TOP + (1 - (y - y0) / (y1 - y0 || 1)) * (HIGH - TOP - FOOT);
  const xs = [...new Set(all.map((p) => p.x))].sort((a, b) => a - b);
  const at = (x: number) => all.find((p) => p.x === x)!.at;
  const labels = xs.length > 2 && width > 260 ? [xs[0]!, xs[Math.floor((xs.length - 1) / 2)]!, xs.at(-1)!] : [xs[0]!, xs.at(-1)!];
  const move = (e: PointerEvent) => {
    const x = e.clientX - e.currentTarget.getBoundingClientRect().left;
    setOn(xs.reduce((a, b) => (Math.abs(px(b) - x) < Math.abs(px(a) - x) ? b : a), xs[0]!));
  };
  const step = (by: number) => setOn(xs[Math.min(xs.length - 1, Math.max(0, (on === null ? (by > 0 ? -1 : xs.length) : xs.indexOf(on)) + by))]!);
  const now = on ?? xs.at(-1)!;
  return (
    <>
      {/* What is under the pointer, otherwise the last one: nothing jumps when the pointer comes. */}
      <div className="chart__now" id={id} aria-live="polite">
        <b>{at(now)}</b>
        {lines.map((l, i) => {
          const p = l.points.find((q) => q.x === now);
          return (
            <span key={l.name}>
              {lines.length > 1 && <i data-s={i} aria-hidden />}
              {lines.length > 1 && `${l.name}: `}
              <strong className="jm-num">{p?.text ?? '—'}</strong>
            </span>
          );
        })}
      </div>
      <div ref={box}>
        <svg
          width={width}
          height={HIGH}
          role="img"
          aria-describedby={id}
          tabIndex={0}
          onPointerMove={move}
          onPointerDown={move}
          onPointerLeave={() => setOn(null)}
          onBlur={() => setOn(null)}
          onKeyDown={(e) => {
            if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
            e.preventDefault();
            step(e.key === 'ArrowRight' ? 1 : -1);
          }}
        >
          {ticks.map((t) => (
            <g key={t}>
              <line className="chart__grid" data-zero={t === 0 || undefined} x1={left} x2={width - right} y1={py(t)} y2={py(t)} />
              <text x={left - 8} y={py(t) + 4} textAnchor="end">{tick(t)}</text>
            </g>
          ))}
          {labels.map((x, i) => (
            <text key={x} x={px(x)} y={HIGH - 6} textAnchor={i === 0 ? 'start' : i === labels.length - 1 ? 'end' : 'middle'}>{at(x)}</text>
          ))}
          {on !== null && <line className="chart__cross" x1={px(on)} x2={px(on)} y1={TOP} y2={HIGH - FOOT} />}
          {lines.map((l, i) => {
            // A year that is missing is a gap, not a slope.
            const gap = 1.6 * Math.min(...xs.slice(1).map((x, k) => x - xs[k]!), Infinity);
            const d = l.points.map((p, k) => `${k && p.x - l.points[k - 1]!.x <= gap ? 'L' : 'M'}${px(p.x).toFixed(1)} ${py(p.y).toFixed(1)}`).join('');
            const p = l.points.find((q) => q.x === now);
            return (
              <g key={l.name}>
                <path data-s={i} d={d} />
                {p && <circle data-s={i} cx={px(p.x)} cy={py(p.y)} r={4.5} />}
              </g>
            );
          })}
        </svg>
      </div>
    </>
  );
}
