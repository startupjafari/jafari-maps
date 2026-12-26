import { LAND, ROWS } from './land';

const RAD = Math.PI / 180;

export interface Dot {
  lon: number;
  sin: number;
  cos: number;
}

/** The land as dots at even distances. */
export function landDots(): Dot[] {
  const bytes = Uint8Array.from(atob(LAND), (c) => c.charCodeAt(0));
  const dots: Dot[] = [];
  let bit = 0;
  for (let row = 0; row < ROWS; row++) {
    const lat = (90 - ((row + 0.5) * 180) / ROWS) * RAD;
    const n = Math.round(2 * ROWS * Math.cos(lat));
    for (let i = 0; i < n; i++, bit++)
      if ((bytes[bit >> 3]! >> (bit & 7)) & 1) dots.push({ lon: (-180 + ((i + 0.5) * 360) / n) * RAD, sin: Math.sin(lat), cos: Math.cos(lat) });
  }
  return dots;
}

/** Orthographic view: x to the right, y down, both in radii; `z` is towards the eye, below 0 it is the far side. */
export function project(d: Dot, lon: number, tilt: number): [x: number, y: number, z: number] {
  const a = d.lon - lon;
  const c = d.cos * Math.cos(a);
  return [d.cos * Math.sin(a), -(d.sin * Math.cos(tilt) - c * Math.sin(tilt)), d.sin * Math.sin(tilt) + c * Math.cos(tilt)];
}

/** Kazakhstan looks at the reader first. */
const START = 67 * RAD;
const TILT = 24 * RAD;
/** One turn in 24 s. */
const SPEED = (2 * Math.PI) / 24_000;

const parallel = (lat: number): Dot[] => Array.from({ length: 121 }, (_, i) => ({ lon: i * 3 * RAD, sin: Math.sin(lat * RAD), cos: Math.cos(lat * RAD) }));
const meridian = (lon: number): Dot[] => Array.from({ length: 61 }, (_, i) => ({ lon: lon * RAD, sin: Math.sin((i * 3 - 90) * RAD), cos: Math.cos((i * 3 - 90) * RAD) }));

function stamp(box: number, r: number, color: string): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = c.height = box;
  const g = c.getContext('2d')!;
  g.fillStyle = color;
  g.arc(box / 2, box / 2, r, 0, 2 * Math.PI);
  g.fill();
  return c;
}

/** Turns the globe on the canvas until the returned function is called. Colours are those of the element. */
export function spinGlobe(canvas: HTMLCanvasElement, still: boolean): () => void {
  const g = canvas.getContext('2d');
  if (!g) return () => {};
  const dots = landDots();
  const net = [-60, -30, 0, 30, 60].map(parallel).concat(Array.from({ length: 12 }, (_, i) => meridian(i * 30)));
  let [lon, last, frame] = [START, 0, 0];
  let stamps: { color: string; box: number; of: HTMLCanvasElement | null } = { color: '', box: 0, of: null };

  const draw = () => {
    const css = canvas.clientWidth;
    const size = Math.round(css * Math.min(devicePixelRatio || 1, 2));
    if (!size) return;
    if (canvas.width !== size) canvas.width = canvas.height = size;
    const color = getComputedStyle(canvas).color;
    const mid = size / 2;
    const r = size * 0.42;
    g.clearRect(0, 0, size, size);
    g.fillStyle = g.strokeStyle = color;

    // The air around it: a glow that begins at the edge.
    const air = g.createRadialGradient(mid, mid, r * 0.98, mid, mid, mid);
    air.addColorStop(0, color);
    // Not `transparent`: on a light page that is grey on the way.
    air.addColorStop(1, color.replace(/^rgb\((.+)\)$/, 'rgba($1, 0)'));
    g.save();
    g.globalAlpha = 0.22;
    g.fillStyle = air;
    g.beginPath();
    g.arc(mid, mid, mid, 0, 2 * Math.PI);
    g.moveTo(mid + r, mid);
    g.arc(mid, mid, r, 0, 2 * Math.PI, true);
    g.fill();
    g.restore();
    g.globalAlpha = 0.07;
    g.beginPath();
    g.arc(mid, mid, r, 0, 2 * Math.PI);
    g.fill();
    g.globalAlpha = 0.5;
    g.lineWidth = size / css;
    g.stroke();

    g.globalAlpha = 0.14;
    g.beginPath();
    for (const line of net) {
      let on = false;
      for (const p of line) {
        const [x, y, z] = project(p, lon, TILT);
        if (z > 0) g[on ? 'lineTo' : 'moveTo'](mid + x * r, mid + y * r);
        on = z > 0;
      }
    }
    g.stroke();

    // One dot is drawn, the rest are its copies: cheap while the engine starts beside it.
    const dot = (r * Math.PI) / ROWS / 2.9;
    const box = Math.ceil(dot * 2) + 2;
    if (stamps.color !== color || stamps.box !== box) {
      stamps = { color, box, of: stamp(box, dot * 0.92, color) };
    }
    for (const d of dots) {
      const [x, y, z] = project(d, lon, TILT);
      if (z <= 0.02) continue;
      g.globalAlpha = 0.3 + 0.7 * z;
      g.drawImage(stamps.of!, mid + x * r - box / 2, mid + y * r - box / 2);
    }
  };
  let wait = 0;
  const tick = (now: number) => {
    frame = requestAnimationFrame(tick);
    // It never takes more than a fifth of a weak processor from the engine that starts beside it.
    if (now - last < wait) return;
    // While the engine starts, frames are missed: the globe then waits instead of jumping.
    if (last) lon -= Math.min(now - last, 50 + wait) * SPEED;
    last = now;
    const start = performance.now();
    draw();
    const cost = performance.now() - start;
    wait = cost > 4 ? Math.min(cost * 5, 250) : 0;
  };
  draw();
  if (!still) frame = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(frame);
}
