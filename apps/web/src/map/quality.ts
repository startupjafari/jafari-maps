import type { JafariMap, Profile } from '@jafari/maps';
import { settings } from '../lib/settings';
import { isObject, load, save } from '../lib/storage';

const LADDER: readonly Profile[] = ['performance', 'balanced', 'ultra'];
const WEEK = 7 * 86_400_000;

/** Frames of a moving map that make one judgement. */
const FRAMES = 60;
/** Longer than this between frames is stutter, ms. `ultra` gives nothing up by itself, so it has less patience. */
const SLOW = { performance: Infinity, balanced: 34, ultra: 24 };
/** Bad judgements before a step down: `balanced` first draws fewer pixels, and needs the time for that. */
const BAD = { performance: 1, balanced: 3, ultra: 2 };
const FAST = 20;
/** Good judgements before a step up: some six seconds of movement. */
const GOOD = 6;

export interface Learnt {
  profile: Profile;
  /** The level that was too much for the device, and when that was seen. */
  failed: { profile: Profile; at: number } | null;
}

/** Finds the best picture the device draws fluently. Pure: time and frames come from outside. */
export class AutoQuality {
  private gaps: number[] = [];
  private bad = 0;
  private good = 0;

  constructor(readonly learnt: Learnt, private readonly clock: () => number = Date.now) {}

  /** One gap between frames of a moving map; `whole`: it is drawn with every pixel of the screen. True when the profile has changed. */
  frame(gap: number, whole: boolean): boolean {
    // Pauses are not slow frames.
    if (gap <= 0 || gap > 400) return false;
    this.gaps.push(gap);
    if (this.gaps.length < FRAMES) return false;
    const typical = this.gaps.sort((a, b) => a - b)[FRAMES >> 1]!;
    this.gaps = [];
    const { profile } = this.learnt;
    this.bad = typical > SLOW[profile] ? this.bad + 1 : 0;
    this.good = typical < FAST && whole ? this.good + 1 : 0;
    if (this.bad >= BAD[profile]) {
      this.learnt.failed = { profile, at: this.clock() };
      return this.go(-1);
    }
    return this.good >= GOOD && this.go(1);
  }

  private go(by: -1 | 1): boolean {
    [this.bad, this.good] = [0, 0];
    const next = LADDER[LADDER.indexOf(this.learnt.profile) + by];
    const { failed } = this.learnt;
    if (!next || (by > 0 && failed && this.clock() - failed.at < WEEK && LADDER.indexOf(next) >= LADDER.indexOf(failed.profile))) return false;
    this.learnt.profile = next;
    return true;
  }
}

const isProfile = (v: unknown): v is Profile => LADDER.includes(v as Profile);
/** What was learnt before; a new device is judged by its memory and processor. */
export function remembered(): Learnt {
  const v = load('quality', isObject, {});
  const f = isObject(v.failed) && isProfile(v.failed.profile) && typeof v.failed.at === 'number' ? { profile: v.failed.profile, at: v.failed.at } : null;
  if (isProfile(v.profile)) return { profile: v.profile, failed: f };
  const { deviceMemory = 8, hardwareConcurrency = 8 } = navigator as { deviceMemory?: number; hardwareConcurrency?: number };
  return { profile: deviceMemory <= 2 || hardwareConcurrency <= 2 ? 'performance' : 'balanced', failed: f };
}

/** Watches the frames of the map while it moves. Returns the end of the watch. */
export function watchQuality(map: JafariMap, auto: AutoQuality): () => void {
  let [last, frame] = [0, 0];
  const tick = (now: number) => {
    frame = 0;
    if (!map.isMoving() || document.hidden) return void (last = 0);
    if (last) {
      const { profile } = auto.learnt;
      const whole = profile === 'performance' || map.stats().pixelRatio >= Math.min(devicePixelRatio || 1, 3) * 0.99;
      if (auto.frame(now - last, whole)) {
        map.setProfile(auto.learnt.profile);
        settings.set({ profile: auto.learnt.profile });
        save('quality', auto.learnt);
      }
    }
    last = now;
    frame = requestAnimationFrame(tick);
  };
  const off = map.on('move', () => void (frame ||= requestAnimationFrame(tick)));
  return () => (off(), cancelAnimationFrame(frame));
}
