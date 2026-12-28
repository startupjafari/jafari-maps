import { ApiError, isAbort } from './api';

/** The server takes up to 8 MiB at once; half of it moves the progress twice as often. */
export const CHUNK = 4 * 1024 * 1024;

export interface Transport {
  /** Sends a part and returns the new offset. */
  put(offset: number, chunk: Blob, signal: AbortSignal): Promise<number>;
  /** Where the server stands; null when it no longer knows the upload. */
  offset(signal: AbortSignal): Promise<number | null>;
  /** Resolves after a pause; rejects when aborted. */
  wait(ms: number, signal: AbortSignal): Promise<void>;
}

/** Trouble that passes by itself: the connection, a restart of the server, its limits. */
const passing = (e: unknown): e is ApiError => e instanceof ApiError && (e.status === 0 || e.status === 429 || e.status >= 500) && e.status !== 507;

/** Sends `file` from `start` in parts. After a break it asks the server where to go on, so
 *  nothing is sent twice and nothing is skipped. Gives up only on a refusal or an abort. */
export async function sendFile(file: Blob, start: number, t: Transport, on: (e: { offset: number; waiting: boolean }) => void, signal: AbortSignal) {
  let offset = start;
  let failures = 0;
  while (offset < file.size) {
    try {
      const next = await t.put(offset, file.slice(offset, offset + CHUNK), signal);
      if (!(next > offset)) throw new ApiError('bad_response', 0, 'the upload does not move');
      offset = next;
      failures = 0;
      on({ offset, waiting: false });
    } catch (e) {
      if (signal.aborted || isAbort(e)) throw e;
      const moved = e instanceof ApiError && e.status === 409;
      if (!moved && !passing(e)) throw e;
      if (moved && failures > 3) throw e;
      for (;;) {
        if (failures || !moved) {
          on({ offset, waiting: true });
          await t.wait(Math.max((e.retryAfter ?? 0) * 1000, Math.min(30_000, 1000 * 2 ** Math.min(failures, 5))), signal);
        }
        failures += 1;
        try {
          const known = await t.offset(signal);
          // The last part arrived, only its answer was lost: the server has already published the file.
          if (known === null && offset + CHUNK >= file.size) return;
          if (known === null) throw new ApiError('upload_gone', 404, 'the upload is gone');
          offset = known;
          on({ offset, waiting: false });
          break;
        } catch (x) {
          if (signal.aborted || !passing(x)) throw x;
        }
      }
    }
  }
}

export const pause = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const stop = () => {
      clearTimeout(timer);
      removeEventListener('online', done);
      reject(new DOMException('Aborted', 'AbortError'));
    };
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener('abort', stop);
      removeEventListener('online', done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    // No need to sit out the pause once the network is back.
    addEventListener('online', done);
    signal.addEventListener('abort', stop, { once: true });
  });
