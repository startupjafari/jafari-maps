import type { JafariMap, Profile } from '@jafari/maps';
import { settings } from '../lib/settings';
import { isObject, load, save } from '../lib/storage';

const LADDER: readonly Profile[] = ['performance', 'balanced', 'ultra'];
const WEEK = 7 * 86_400_000;

/** Frames of a moving map that make one judgement. */
const FRAMES = 40;
/** Longer than this between frames is stutter, ms. `ultra` gives nothing up by itself, so it has less patience. */
const SLOW = { performance: Infinity, balanced: 34, ultra: 24 };
/** Bad judgements before a step down: `balanced` first draws fewer pixels, and needs the time for that. */
const BAD = { performance: 1, balanced: 3, ultra: 2 };
/** Hardly a movement any more: it counts twice, ms. */
const STUCK = 50;
const FAST = 20;
/** Good judgements before a step up: some six seconds of movement. */
const GOOD = 9;
/** Longer gaps are pauses, ms, unless the map was waiting for the GPU all the time: so many of those are too much. */
const PAUSE = 400;
const STALLS = 3;
/** A richer picture costs a heavy frame: it waits until the map has stood this long, ms. Turns of a wheel come one after another. */
const REST = 400;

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
  private stalls = 0;

  constructor(readonly learnt: Learnt, private readonly clock: () => number = Date.now) {}

  /**
   * One gap between drawn frames of a moving map; `whole`: it is drawn with every pixel of the screen; `behind`: the page was awake
   * all that time. True when the profile has changed.
   */
  frame(gap: number, whole: boolean, behind = false): boolean {
    if (gap <= 0) return false;
    if (gap > PAUSE) return behind && ++this.stalls >= STALLS && this.fail();
    this.gaps.push(gap);
    if (this.gaps.length < FRAMES) return false;
    const typical = this.gaps.sort((a, b) => a - b)[FRAMES >> 1]!;
    this.gaps = [];
    this.stalls = 0;
    const { profile } = this.learnt;
    this.bad = typical > SLOW[profile] ? this.bad + (typical > STUCK ? 2 : 1) : 0;
    this.good = typical < FAST && whole ? this.good + 1 : 0;
    if (this.bad >= BAD[profile]) return this.fail();
    return this.good >= GOOD && this.go(1);
  }

  private fail(): boolean {
    this.learnt.failed = { profile: this.learnt.profile, at: this.clock() };
    return this.go(-1);
  }

  private go(by: -1 | 1): boolean {
    [this.bad, this.good, this.stalls] = [0, 0, 0];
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
  return { profile: deviceMemory <= 2 || hardwareConcurrency <= 2 || (deviceMemory <= 4 && hardwareConcurrency <= 4) ? 'performance' : 'balanced', failed: f };
}

/** Watches the frames of the map while it moves. Returns the end of the watch. */
export function watchQuality(map: JafariMap, auto: AutoQuality): () => void {
  // Frames of the browser say nothing: it has them also while the GPU is seconds behind. Those of the map count.
  let [last, frame, seen, ticks] = [0, 0, 0, 0];
  let waiting = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const apply = () => {
    waiting = false;
    map.setProfile(auto.learnt.profile);
    settings.set({ profile: auto.learnt.profile });
    save('quality', auto.learnt);
  };
  const tick = (now: number) => {
    frame = 0;
    if (!map.isMoving() || document.hidden) return void (last = ticks = 0);
    frame = requestAnimationFrame(tick);
    const { drawn, pixelRatio, recording } = map.stats();
    // Pictures of a film come as fast as they can be written: that says nothing of the device.
    // While a step up waits the map is still drawn the old way: that says nothing of the new one.
    if (recording || waiting) return void (last = ticks = 0);
    ticks++;
    if (last && drawn === seen) return;
    if (last) {
      const { profile } = auto.learnt;
      const whole = profile === 'performance' || pixelRatio >= Math.min(devicePixelRatio || 1, 3) * 0.99;
      if (auto.frame(now - last, whole, ticks > 10)) {
        waiting = LADDER.indexOf(auto.learnt.profile) > LADDER.indexOf(profile);
        // A step down helps at once.
        if (!waiting) apply();
      }
    }
    [last, seen, ticks] = [now, drawn, 0];
  };
  const rest = () => {
    clearTimeout(timer);
    if (waiting) timer = setTimeout(() => !map.isMoving() && apply(), REST);
  };
  const offs = [map.on('move', () => (clearTimeout(timer), void (frame ||= requestAnimationFrame(tick)))), map.on('moveend', rest)];
  return () => (offs.forEach((off) => off()), clearTimeout(timer), cancelAnimationFrame(frame));
}
