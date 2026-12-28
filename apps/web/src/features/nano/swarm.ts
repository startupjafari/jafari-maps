/* The search as it is seen: lights leave the line, go round the planet before and behind it, a net of light and arcs search its surface.
 * When it is found they fall together into one point. One canvas and ready pictures of the lights: nothing is laid out or painted by the page. */
export type V3 = readonly [number, number, number];
export interface Disc {
  x: number;
  y: number;
  r: number;
}

const TURN = 2 * Math.PI;
/** The planes in which the lights go round, leaning towards us and to the side. */
const PLANES = [
  [1.18, -0.42],
  [1.24, 0.55],
  [1.02, 0.08],
] as const;
const COLOURS = ['108,168,255', '53,201,154', '156,136,255', '233,241,255'] as const;
export const FLIGHT = 950;
export const FALL = 700;
/** Shorter than this it is not seen: what is found sooner is shown at once, and the lights fall while the camera is on its way. */
export const LEAST = 1500;

/** A point of a way round the planet in units of its radius: x to the right, y down, z towards us. */
export function roundAt(angle: number, far: number, lean: number, side: number): V3 {
  const [x, y] = [Math.cos(angle) * far, Math.sin(angle) * far];
  const [down, near] = [y * Math.cos(lean), y * Math.sin(lean)];
  return [x * Math.cos(side) - down * Math.sin(side), x * Math.sin(side) + down * Math.cos(side), near];
}
/** Behind the planet and covered by it. */
export const covered = ([x, y, z]: V3) => z < 0 && x * x + y * y < 1;
/** A point of the net: `lon` and `lat` in radians, the axis leans to the right. */
export function netAt(lon: number, lat: number): V3 {
  const [x, y, z] = [Math.cos(lat) * Math.sin(lon), -Math.sin(lat), Math.cos(lat) * Math.cos(lon)];
  const [c, s] = [Math.cos(0.38), Math.sin(0.38)];
  return [x * c - y * s, x * s + y * c, z];
}
/** From one point of the surface to another, above it in the middle. */
export function arcAt(a: V3, b: V3, t: number): V3 {
  const angle = Math.acos(Math.max(-1, Math.min(1, a[0] * b[0] + a[1] * b[1] + a[2] * b[2])));
  const lift = 1 + 0.32 * Math.sin(Math.PI * t) * Math.min(1, angle);
  const [p, q] = angle < 1e-3 ? [1 - t, t] : [Math.sin((1 - t) * angle) / Math.sin(angle), Math.sin(t * angle) / Math.sin(angle)];
  return [(a[0] * p + b[0] * q) * lift, (a[1] * p + b[1] * q) * lift, (a[2] * p + b[2] * q) * lift];
}
const smooth = (t: number) => t * t * (3 - 2 * t);
const part = (t: number) => Math.max(0, Math.min(1, t));

function lights(): HTMLCanvasElement[] {
  return COLOURS.map((c) => {
    const el = Object.assign(document.createElement('canvas'), { width: 32, height: 32 });
    const g = el.getContext('2d')!;
    const glow = g.createRadialGradient(16, 16, 0, 16, 16, 16);
    for (const [at, fill] of [[0, 'rgba(255,255,255,1)'], [0.16, `rgba(${c},0.95)`], [0.4, `rgba(${c},0.3)`], [1, `rgba(${c},0)`]] as const) glow.addColorStop(at, fill);
    g.fillStyle = glow;
    g.fillRect(0, 0, 32, 32);
    return el;
  });
}

export interface Swarm {
  /** `fast`: what was asked is understood and is looked for. `at`: whether the planet itself is seen. */
  draw(now: number, disc: Disc, how: { fast: boolean; planet: boolean }): void;
  /** Found: they fall together from now on; `null`: it is looked for again. */
  fall(now: number | null): void;
}

/** `from`: the middle of the line on the canvas, px. */
export function swarmOn(canvas: HTMLCanvasElement, from: readonly [number, number], many = 230): Swarm | null {
  const g = canvas.getContext('2d');
  if (!g) return null;
  const pictures = lights();
  const rand = Math.random;
  const all = Array.from({ length: many }, (_, i) => ({
    plane: PLANES[i % PLANES.length]!,
    angle: rand() * TURN,
    far: 1.22 + 0.5 * rand() ** 1.6,
    speed: (0.7 + rand() * 0.8) * (i % PLANES.length === 1 ? -1 : 1),
    size: 3.5 + 10 * rand() ** 3,
    picture: pictures[rand() < 0.16 ? 3 : i % PLANES.length]!,
    born: rand() * 1500,
    bend: rand() - 0.5,
  }));
  const spot = (): readonly [number, number] => [rand() * TURN, (rand() - 0.5) * 2];
  const arcs = Array.from({ length: 7 }, (_, i) => ({ a: spot(), b: spot(), born: 500 + i * 260, colour: COLOURS[i % 3]! }));
  let [begun, before, clock, falling, slow, seen] = [0, 0, 0, 0, 16, 0];
  let weak = false;

  const draw: Swarm['draw'] = (now, { x, y, r }, { fast, planet }) => {
    begun ||= now;
    const passed = before ? now - before : 16;
    before = now;
    // A weak device gets fewer lights, not a slow planet.
    slow += (passed - slow) * 0.08;
    if (++seen > 25 && slow > 30) weak = true;
    clock += Math.min(passed, 60) * (fast ? 1.7 : 1);
    const age = now - begun;
    const fall = falling ? part((now - Math.max(falling, begun + LEAST)) / FALL) : 0;
    const scale = canvas.width / canvas.clientWidth || 1;
    g.setTransform(scale, 0, 0, scale, 0, 0);
    g.clearRect(0, 0, canvas.clientWidth, canvas.clientHeight);
    g.globalCompositeOperation = 'lighter';
    const turn = clock * 0.00042;

    const net = part((age - 350) / 900) * (1 - fall);
    if (net > 0) {
      g.lineWidth = 1;
      g.strokeStyle = `rgba(143,190,255,${((planet ? 0.34 : 0.45) + 0.08 * Math.sin(clock * 0.003)) * net})`;
      g.beginPath();
      const line = (at: (t: number) => V3, steps: number) => {
        let pen = false;
        for (let i = 0; i <= steps; i++) {
          const p = at(i / steps);
          const front = p[2] > 0;
          if (front && pen) g.lineTo(x + p[0] * r, y + p[1] * r);
          else if (front) g.moveTo(x + p[0] * r, y + p[1] * r);
          pen = front;
        }
      };
      for (let i = 0; i < 12; i++) line((t) => netAt((i / 12) * TURN + turn, (t - 0.5) * Math.PI), 20);
      for (const lat of [-1, -0.5, 0, 0.5, 1]) line((t) => netAt(t * TURN, lat), 48);
      g.stroke();
    }

    if (!weak && !falling)
      for (const one of arcs) {
        const t = (clock - one.born) / 1500;
        if (t < 0) continue;
        if (t > 1.35) {
          Object.assign(one, { a: one.b, b: spot(), born: clock + rand() * 300 });
          continue;
        }
        const [a, b] = [netAt(one.a[0] + turn, one.a[1]), netAt(one.b[0] + turn, one.b[1])];
        const [head, tail] = [smooth(part(t)), smooth(part(t - 0.35))];
        g.strokeStyle = `rgba(${one.colour},0.85)`;
        g.lineWidth = 1.6;
        g.beginPath();
        let pen = false;
        for (let i = 0; i <= 18; i++) {
          const p = arcAt(a, b, tail + ((head - tail) * i) / 18);
          const front = !covered(p);
          if (front) g[pen ? 'lineTo' : 'moveTo'](x + p[0] * r, y + p[1] * r);
          pen = front;
        }
        g.stroke();
        const tip = arcAt(a, b, head);
        if (!covered(tip) && t < 1) g.drawImage(pictures[3]!, x + tip[0] * r - 9, y + tip[1] * r - 9, 18, 18);
      }

    const pull = 1 - fall * fall;
    const count = weak ? all.length >> 1 : all.length;
    // Every light draws a tail of itself as it was a moment ago.
    for (let ghost = weak ? 0 : 7; ghost >= 0; ghost--) {
      const ago = ghost * 15;
      for (let i = 0; i < count; i++) {
        const one = all[i]!;
        const life = age - one.born - ago;
        if (life <= 0) continue;
        const p = roundAt(one.angle + one.speed * (clock - ago) * 0.0013 + fall * 2.4 * Math.sign(one.speed), one.far, one.plane[0], one.plane[1]);
        const way = part(life / FLIGHT);
        if (way === 1 && !falling && covered(p)) continue;
        let [px, py] = [x + p[0] * r * pull, y + p[1] * r * pull];
        if (way < 1) {
          // Out of the line in a wide bow.
          const k = smooth(way);
          const [bx, by] = [(from[0] + x) / 2 + one.bend * r * 2.2, Math.min(from[1], y) - r * (0.4 + one.bend)];
          [px, py] = [(1 - k) ** 2 * from[0] + 2 * k * (1 - k) * bx + k * k * px, (1 - k) ** 2 * from[1] + 2 * k * (1 - k) * by + k * k * py];
        }
        const size = one.size * (1 + 0.35 * p[2]) * (1 - 0.55 * fall) * (2.6 - ghost * 0.26);
        g.globalAlpha = Math.max(0, Math.min(1, life / 200) * (0.75 + 0.2 * p[2]) * (1 - 0.6 * fall - 0.4 * fall ** 6) * (ghost ? 0.5 - ghost * 0.06 : 1));
        g.drawImage(one.picture, px - size / 2, py - size / 2, size, size);
      }
    }
    g.globalAlpha = 1;

    if (fall > 0.55) {
      // The point where all of them meet lights up.
      const k = (fall - 0.55) / 0.45;
      const size = r * (0.5 + 2.6 * k);
      g.globalAlpha = Math.sin(Math.PI * k);
      g.drawImage(pictures[0]!, x - size / 2, y - size / 2, size, size);
      g.globalAlpha = 1;
    }
  };
  return { draw, fall: (now) => void (falling = now === null ? 0 : falling || now) };
}
