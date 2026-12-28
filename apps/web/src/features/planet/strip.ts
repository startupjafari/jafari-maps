/** A strip of heights: rows along the line, each from its left edge to the right one. */
export interface Strip {
  along: number;
  across: number;
  /** Metres. */
  long: number;
  wide: number;
  heights: readonly (number | null)[];
}
export interface Look {
  width: number;
  height: number;
  /** Degrees around the upright axis. */
  turn: number;
  /** How many times higher than in truth. */
  times: number;
  /** Of the line in the middle. */
  color: string;
  dark: boolean;
}
type P = readonly [x: number, y: number, depth: number];

/** Seen from this high above the horizon, degrees. */
const TILT = 34;
const rad = Math.PI / 180;

/** Corners of the strip on the picture; `null` where the height is unknown. The picture fits whatever the turn is. */
export function corners(s: Strip, o: Pick<Look, 'width' | 'height' | 'turn' | 'times'>): (P | null)[] {
  const known = s.heights.filter((h) => h !== null);
  const lo = known.reduce((a, b) => Math.min(a, b), Infinity);
  const hi = known.reduce((a, b) => Math.max(a, b), -Infinity);
  const [sin, cos] = [Math.sin(o.turn * rad), Math.cos(o.turn * rad)];
  const [up, down] = [Math.cos(TILT * rad), Math.sin(TILT * rad)];
  const tall = (hi - lo) * o.times;
  const wide = Math.hypot(s.long, s.wide);
  const scale = Math.min((o.width - 16) / wide, (o.height - 16) / (wide * down + tall * up));
  return s.heights.map((h, k) => {
    if (h === null) return null;
    const [i, j] = [Math.floor(k / s.across), k % s.across];
    const [x, y] = [(i / (s.along - 1) - 0.5) * s.long, (0.5 - j / (s.across - 1)) * s.wide];
    const [u, v] = [x * cos - y * sin, x * sin + y * cos];
    const z = (h - lo) * o.times - tall / 2;
    return [o.width / 2 + u * scale, o.height / 2 - (v * down + z * up) * scale, v];
  });
}

/** Draws from the far cells to the near ones: a nearer one covers what is behind it. */
export function strip3d(g: CanvasRenderingContext2D, s: Strip, o: Look): void {
  g.clearRect(0, 0, o.width, o.height);
  const p = corners(s, o);
  const metres = [s.long / (s.along - 1), s.wide / (s.across - 1)] as const;
  const cells: { at: number; depth: number; light: number }[] = [];
  for (let i = 0; i < s.along - 1; i++)
    for (let j = 0; j < s.across - 1; j++) {
      const at = i * s.across + j;
      const four = [p[at], p[at + 1], p[at + s.across], p[at + s.across + 1]];
      if (four.some((q) => !q)) continue;
      const h = (k: number) => s.heights[k]! * o.times;
      // Light from the left, half-way up: the same whatever way the strip is turned.
      const [dx, dy] = [(h(at + s.across) - h(at)) / metres[0], (h(at) - h(at + 1)) / metres[1]];
      const [sin, cos] = [Math.sin(o.turn * rad), Math.cos(o.turn * rad)];
      const [lx, ly, lz] = [-cos * 0.62 + sin * 0.3, sin * 0.62 + cos * 0.3, 0.72];
      const light = Math.max(0, (-dx * lx - dy * ly + lz) / Math.hypot(dx, dy, 1));
      cells.push({ at, depth: four.reduce((d, q) => d + q![2], 0), light });
    }
  cells.sort((a, b) => b.depth - a.depth);
  for (const { at, light } of cells) {
    const tone = Math.round((o.dark ? 34 : 70) + light * (o.dark ? 180 : 165));
    g.fillStyle = `rgb(${Math.min(255, tone)} ${Math.min(255, tone)} ${Math.min(255, tone + 5)})`;
    g.strokeStyle = g.fillStyle;
    g.lineWidth = 0.7;
    const path = [at, at + 1, at + s.across + 1, at + s.across].map((k) => p[k]!);
    g.beginPath();
    path.forEach(([x, y], n) => (n ? g.lineTo(x, y) : g.moveTo(x, y)));
    g.closePath();
    g.fill();
    g.stroke();
  }
  // The measured line itself, over everything: it must be found whatever hides it.
  g.strokeStyle = o.color;
  g.lineWidth = 2;
  g.lineJoin = 'round';
  g.beginPath();
  let down = false;
  for (let i = 0; i < s.along; i++) {
    const q = p[i * s.across + (s.across >> 1)];
    if (q) (down ? g.lineTo(q[0], q[1]) : g.moveTo(q[0], q[1]));
    down = !!q;
  }
  g.stroke();
}
