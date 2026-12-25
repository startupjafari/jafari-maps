import type { Profile, Quality } from './types.js';

/** What a profile means for sharpness and memory. */
export const QUALITY_OF: Readonly<Record<Profile, Quality>> = { performance: 'low', balanced: 'auto', ultra: 'high' };

export interface Device {
  /** `devicePixelRatio`. */
  ratio: number;
  /** Gigabytes, where the browser tells. */
  memory: number | undefined;
}

/** Frames that decide: about half a second of movement. */
const FRAMES = 24;
/** More than this between frames looks like stutter, ms. */
const SLOW = 34;
const FAST = 20;
/** Good frames before a sharper picture is tried again. */
const PATIENCE = 180;
const STEPS = [1, 0.75, 0.55];
/** The picture is never coarser than this. */
const COARSEST = 0.75;

const median = (v: readonly number[]) => [...v].sort((a, b) => a - b)[v.length >> 1]!;

/**
 * Keeps the map fluent: when the GPU cannot fill the pixels in time there will be fewer of them. Only frames of a moving
 * map count, and only if the processor is not what takes the time: sharpness would not help it.
 */
export class Sharpness {
  private level = 0;
  /** Levels that were tried again and failed again. */
  private readonly hopeless = new Set<number>();
  private rising = false;
  private last: number | null = null;
  private gaps: number[] = [];
  private costs: number[] = [];
  private good = 0;

  constructor(private mode: Quality, private device: Device) {}

  private get weak(): boolean {
    return this.mode === 'low' || (this.mode === 'auto' && (this.device.memory ?? 4) <= 2);
  }

  /** Bytes for tiles. */
  get budget(): number {
    return (this.weak ? 96 : (this.device.memory ?? 4) <= 4 && this.mode !== 'high' ? 192 : 320) * 2 ** 20;
  }

  /** Samples per pixel for edges of areas. */
  get samples(): 1 | 4 {
    return this.weak ? 1 : 4;
  }

  /** What was learnt about the device under another mode does not hold. */
  use(mode: Quality): void {
    if (mode === this.mode) return;
    this.mode = mode;
    this.level = 0;
    this.hopeless.clear();
    this.forget();
  }

  /** Pixels per CSS pixel. */
  get ratio(): number {
    const { ratio, memory } = this.device;
    const most = this.mode === 'low' ? 1 : this.mode === 'auto' && (memory ?? 8) <= 2 ? 1.5 : 3;
    const top = Math.min(ratio || 1, most);
    return Math.max(top * STEPS[this.level]!, Math.min(top, COARSEST));
  }

  /** The window went to another screen. */
  moved(ratio: number): void {
    if (ratio === this.device.ratio) return;
    this.device = { ...this.device, ratio };
    this.level = 0;
    this.hopeless.clear();
    this.forget();
  }

  private forget(): void {
    this.gaps = [];
    this.costs = [];
    this.good = 0;
  }

  private go(level: number): boolean {
    const before = this.ratio;
    this.rising = level < this.level;
    this.level = level;
    this.forget();
    return this.ratio !== before;
  }

  /** A frame was drawn at `now` and took `cost` ms of the processor. True when `ratio` has changed. */
  frame(now: number, cost: number, moving: boolean): boolean {
    const gap = this.last === null ? 0 : now - this.last;
    this.last = moving ? now : null;
    // Pauses are not slow frames.
    if (this.mode === 'high' || !moving || gap <= 0 || gap > 400) return false;
    this.gaps.push(gap);
    this.costs.push(cost);
    if (this.gaps.length < FRAMES) return false;
    const typical = median(this.gaps);
    const busy = median(this.costs);
    this.gaps = [];
    this.costs = [];
    if (typical > SLOW && busy < typical * 0.5) {
      if (this.rising) this.hopeless.add(this.level);
      return this.level + 1 < STEPS.length && this.go(this.level + 1);
    }
    this.good = typical < FAST ? this.good + FRAMES : 0;
    if (this.good < PATIENCE) return false;
    this.rising = false;
    this.good = 0;
    return this.level > 0 && !this.hopeless.has(this.level - 1) && this.go(this.level - 1);
  }
}
