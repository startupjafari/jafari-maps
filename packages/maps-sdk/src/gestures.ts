import type { Engine } from './engine.js';

type Point = [number, number];

export interface GestureHost {
  engine(): Engine;
  /** Draw soon: something has changed. */
  wake(): void;
  /** Rotation and tilt go around this point. */
  pivot(): Point;
  reducedMotion(): boolean;
  tap(kind: 'click' | 'dblclick' | 'contextmenu', at: Point, e: Event, touch: boolean): void;
  hover(at: Point | null): void;
  moveEnd(): void;
}

const TAP_MOVE = 6;
const TAP_TIME = 500;
const LONG_PRESS = 550;
/** Speeds are measured over this time before the release, ms. */
const MEMORY = 90;
/** Smoothing time of wheel zoom, ms. */
const WHEEL = 70;

type Mode = 'none' | 'pan' | 'rotate' | 'pinch' | 'tilt';

interface Finger {
  start: Point;
  now: Point;
}

/** Pointer, wheel and keyboard input. Moves the camera only through the engine. */
export class Gestures {
  private readonly off = new AbortController();
  private readonly fingers = new Map<number, Finger>();
  private mode: Mode = 'none';
  private began = 0;
  private moved = false;
  private touch = false;
  private lastTap: { time: number; at: Point } | null = null;
  private press: ReturnType<typeof setTimeout> | undefined;
  private trail: { time: number; pan: Point; zoom: number; turn: number }[] = [];
  private twist = 0;
  private twisting = false;
  private zoomLeft = 0;
  private zoomAt: Point = [0, 0];
  private zoomTime = 0;

  constructor(
    private readonly el: HTMLElement,
    private readonly host: GestureHost,
  ) {
    const o = { signal: this.off.signal };
    el.addEventListener('pointerdown', this.down, o);
    el.addEventListener('pointermove', this.move, o);
    el.addEventListener('pointerup', this.up, o);
    el.addEventListener('pointercancel', this.up, o);
    el.addEventListener('pointerleave', () => this.fingers.size || host.hover(null), o);
    el.addEventListener('wheel', this.wheel, { ...o, passive: false });
    el.addEventListener('keydown', this.key, o);
    el.addEventListener('contextmenu', (e) => e.preventDefault(), o);
  }

  close(): void {
    this.off.abort();
    clearTimeout(this.press);
  }

  /** A finger or a wheel is still moving the map. */
  get active(): boolean {
    return (this.fingers.size > 0 && this.moved) || this.zoomLeft !== 0;
  }

  /** Called before every frame. */
  step(now: number): void {
    if (this.zoomLeft === 0) return;
    const dt = Math.min(Math.max(now - this.zoomTime, 0), 50);
    this.zoomTime = now;
    let part = this.zoomLeft * (1 - Math.exp(-dt / WHEEL));
    if (Math.abs(this.zoomLeft) < 0.002 || this.host.reducedMotion()) part = this.zoomLeft;
    this.zoomLeft -= part;
    this.host.engine().adjust(this.zoomAt[0], this.zoomAt[1], part, 0, 0);
    if (this.zoomLeft === 0) this.host.moveEnd();
    this.host.wake();
  }

  zoomBy(levels: number, at: Point): void {
    this.host.engine().stop();
    if (this.zoomLeft === 0) this.zoomTime = performance.now();
    this.zoomLeft = Math.min(Math.max(this.zoomLeft + levels, -4), 4);
    this.zoomAt = at;
    this.host.wake();
  }

  private at(e: MouseEvent): Point {
    const r = this.el.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  private readonly down = (e: PointerEvent): void => {
    if (e.pointerType === 'mouse' && this.fingers.size > 0) return;
    if (e.button > 2) return;
    const p = this.at(e);
    this.host.engine().stop();
    this.zoomLeft = 0;
    // Who leads the camera learns that it is taken.
    this.host.wake();
    this.host.hover(null);
    this.el.setPointerCapture(e.pointerId);
    this.fingers.set(e.pointerId, { start: p, now: p });
    this.trail = [];
    this.touch = e.pointerType !== 'mouse';
    if (this.fingers.size === 1) {
      this.began = e.timeStamp;
      this.moved = false;
      this.mode = e.button === 2 || (e.button === 0 && e.ctrlKey) ? 'rotate' : 'pan';
      if (this.touch) {
        this.press = setTimeout(() => {
          if (this.moved || this.fingers.size !== 1) return;
          this.moved = true;
          this.mode = 'none';
          this.host.tap('contextmenu', p, e, true);
        }, LONG_PRESS);
      }
    } else {
      clearTimeout(this.press);
      this.moved = true;
      this.mode = 'none';
      this.twist = 0;
      this.twisting = false;
      for (const f of this.fingers.values()) f.start = f.now;
    }
  };

  private readonly move = (e: PointerEvent): void => {
    const finger = this.fingers.get(e.pointerId);
    const p = this.at(e);
    if (!finger) {
      if (e.pointerType === 'mouse') this.host.hover(p);
      return;
    }
    const before = finger.now;
    if (!this.moved) {
      if (Math.hypot(p[0] - finger.start[0], p[1] - finger.start[1]) < (this.touch ? TAP_MOVE * 1.5 : TAP_MOVE / 2)) return;
      this.moved = true;
      clearTimeout(this.press);
      this.el.style.cursor = this.mode === 'rotate' ? 'move' : 'grabbing';
    }
    const others = [...this.fingers.entries()].filter(([id]) => id !== e.pointerId);
    const engine = this.host.engine();
    if (others.length === 0) {
      finger.now = p;
      const d: Point = [p[0] - before[0], p[1] - before[1]];
      if (this.mode === 'pan') {
        engine.drag(before[0], before[1], p[0], p[1]);
        this.remember(e.timeStamp, d, 0, 0);
      } else if (this.mode === 'rotate') {
        const [x, y] = this.host.pivot();
        engine.adjust(x, y, 0, d[0] * 0.35, -d[1] * 0.35);
      }
    } else {
      const other = others[0]![1];
      finger.now = p;
      this.pinch(e.timeStamp, before, p, finger, other);
    }
    this.host.wake();
  };

  private pinch(time: number, before: Point, p: Point, finger: Finger, other: Finger): void {
    const engine = this.host.engine();
    const q = other.now;
    const span = (a: Point, b: Point) => Math.max(Math.hypot(a[0] - b[0], a[1] - b[1]), 8);
    const angle = (a: Point, b: Point) => (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI;
    const wrap = (v: number) => ((((v + 180) % 360) + 360) % 360) - 180;
    if (this.mode === 'none') {
      // Two fingers moving up or down together tilt the map.
      const a = [p[0] - finger.start[0], p[1] - finger.start[1]] as const;
      const b = [q[0] - other.start[0], q[1] - other.start[1]] as const;
      const far = Math.max(Math.hypot(...a), Math.hypot(...b));
      if (far < 8) return;
      const level = Math.abs(finger.start[1] - other.start[1]) < Math.abs(finger.start[0] - other.start[0]);
      const together = Math.sign(a[1]) === Math.sign(b[1]) && Math.min(Math.abs(a[1]), Math.abs(b[1])) > 3;
      const upright = Math.abs(a[1]) > Math.abs(a[0]) * 1.5;
      if (level && upright && !together && far < 20) return; // the second finger has not reported yet
      this.mode = level && upright && together ? 'tilt' : 'pinch';
    }
    if (this.mode === 'tilt') {
      const [x, y] = this.host.pivot();
      // Each finger reports on its own, so each one counts for half.
      engine.adjust(x, y, 0, 0, -(p[1] - before[1]) * 0.25);
      return;
    }
    const from: Point = [(before[0] + q[0]) / 2, (before[1] + q[1]) / 2];
    const to: Point = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
    const zoom = Math.log2(span(p, q) / span(before, q));
    let turn = -wrap(angle(p, q) - angle(before, q));
    this.twist += turn;
    if (!this.twisting) {
      // Rotation starts only on purpose, and then without a jump.
      this.twisting = Math.abs(this.twist) > 9;
      turn = 0;
    }
    engine.drag(from[0], from[1], to[0], to[1]);
    engine.adjust(to[0], to[1], zoom, turn, 0);
    this.remember(time, [to[0] - from[0], to[1] - from[1]], zoom, turn);
  }

  private readonly up = (e: PointerEvent): void => {
    const finger = this.fingers.get(e.pointerId);
    if (!finger) return;
    this.fingers.delete(e.pointerId);
    clearTimeout(this.press);
    this.el.style.cursor = '';
    if (this.fingers.size > 0) {
      // The remaining finger goes on panning; the speed of the pinch stays.
      if (this.mode === 'pinch') this.glide(e.timeStamp, finger.now);
      this.mode = 'pan';
      return;
    }
    const cancelled = e.type === 'pointercancel';
    if (!this.moved) {
      if (cancelled) return;
      if (e.button === 2 || this.mode === 'rotate') {
        this.host.tap('contextmenu', finger.now, e, this.touch);
      } else if (e.timeStamp - this.began < TAP_TIME) {
        this.tapped(e, finger.now);
      }
      return;
    }
    if (this.mode === 'pan' && !cancelled) this.glide(e.timeStamp, finger.now);
    this.host.moveEnd();
    this.host.wake();
  };

  private tapped(e: PointerEvent, at: Point): void {
    this.el.focus({ preventScroll: true });
    this.host.tap('click', at, e, this.touch);
    const last = this.lastTap;
    if (last && e.timeStamp - last.time < 320 && Math.hypot(at[0] - last.at[0], at[1] - last.at[1]) < 30) {
      this.lastTap = null;
      this.host.tap('dblclick', at, e, this.touch);
      this.zoomBy(e.shiftKey ? -1 : 1, at);
    } else {
      this.lastTap = { time: e.timeStamp, at };
    }
  }

  private remember(time: number, pan: Point, zoom: number, turn: number): void {
    this.trail.push({ time, pan, zoom, turn });
    while (this.trail.length && time - this.trail[0]!.time > MEMORY) this.trail.shift();
  }

  private glide(time: number, at: Point): void {
    const recent = this.trail.filter((t) => time - t.time <= MEMORY);
    this.trail = [];
    if (recent.length < 2) return;
    const dt = Math.max(time - recent[0]!.time, 16);
    const sum = (f: (t: (typeof recent)[number]) => number) => recent.reduce((s, t) => s + f(t), 0) / dt;
    const limit = (v: number, m: number) => Math.min(Math.max(v, -m), m);
    const pan: Point = [limit(sum((t) => t.pan[0]), 5), limit(sum((t) => t.pan[1]), 5)];
    this.host.engine().fling(pan[0], pan[1], limit(sum((t) => t.zoom), 0.006), limit(sum((t) => t.turn), 0.4), at[0], at[1], performance.now());
    this.host.wake();
  }

  private readonly wheel = (e: WheelEvent): void => {
    e.preventDefault();
    const unit = e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? 320 : 1;
    // Browsers report a pinch on a touchpad as a wheel with Ctrl.
    const rate = e.ctrlKey ? 0.011 : 0.0032;
    this.zoomBy(Math.min(Math.max(-e.deltaY * unit * rate, -1), 1), this.at(e));
  };

  private readonly key = (e: KeyboardEvent): void => {
    if (e.target !== this.el || e.altKey || e.metaKey || e.ctrlKey) return;
    const engine = this.host.engine();
    const [x, y] = this.host.pivot();
    const [lng, lat, zoom, bearing, pitch] = engine.target() as unknown as [number, number, number, number, number];
    const now = performance.now();
    const go = (dz: number, db: number, dp: number) => engine.ease(lng, lat, zoom + dz, bearing + db, pitch + dp, now, 260);
    const pan = (dx: number, dy: number) => {
      const c = engine.unproject(x + dx, y + dy);
      engine.ease(c[0]!, c[1]!, zoom, bearing, pitch, now, 260);
    };
    const step = 120;
    switch (e.key) {
      case 'ArrowLeft': e.shiftKey ? go(0, -15, 0) : pan(-step, 0); break;
      case 'ArrowRight': e.shiftKey ? go(0, 15, 0) : pan(step, 0); break;
      case 'ArrowUp': e.shiftKey ? go(0, 0, 10) : pan(0, -step); break;
      case 'ArrowDown': e.shiftKey ? go(0, 0, -10) : pan(0, step); break;
      case '+': case '=': go(1, 0, 0); break;
      case '-': case '_': go(-1, 0, 0); break;
      case '0': engine.ease(lng, lat, zoom, 0, 0, now, 300); break;
      default: return;
    }
    e.preventDefault();
    this.host.wake();
  };
}
