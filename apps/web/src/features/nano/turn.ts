import type { JafariMap, Playback } from '@jafari/maps';

/**
 * Turns the planet evenly to the east, degrees a second, for `ms` or until it is stopped. Unlike `setSpin` also on a weak device, where a
 * planet that stands would look like a map that hangs. A gesture on the map ends it.
 */
export function turn(map: JafariMap, speed: number, ms = Infinity): Playback {
  const area = document.getElementById('map');
  let [frame, last, passed, paused, over] = [0, 0, 0, false, false];
  let resolve!: (how: 'finished' | 'stopped') => void;
  const done = new Promise<'finished' | 'stopped'>((r) => (resolve = r));
  const end = (how: 'finished' | 'stopped') => {
    if (over) return;
    over = true;
    cancelAnimationFrame(frame);
    for (const e of ['pointerdown', 'wheel'] as const) area?.removeEventListener(e, taken);
    resolve(how);
  };
  const taken = () => end('stopped');
  for (const e of ['pointerdown', 'wheel'] as const) area?.addEventListener(e, taken, { passive: true });
  const step = (now: number) => {
    if (over) return;
    // After a pause of the browser the planet goes on from where it was.
    const dt = last ? Math.min(100, Math.max(0, now - last)) : 0;
    last = now;
    if (!paused) {
      passed += dt;
      // Sets off softly and, when the end is known, stops softly.
      const k = Math.min(1, passed / 900, Math.max(0.05, (ms - passed) / 900));
      const c = map.camera();
      const lon = c.center[0] + (speed * k * dt) / 1000;
      map.jumpTo({ center: [lon > 180 ? lon - 360 : lon, c.center[1]] });
      if (passed >= ms) return end('finished');
    }
    frame = requestAnimationFrame(step);
  };
  frame = requestAnimationFrame(step);
  return { done, stop: taken, pause: (on) => void (paused = on) };
}
