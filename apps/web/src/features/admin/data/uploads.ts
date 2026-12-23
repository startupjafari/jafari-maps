import { toast } from '@jafari/maps-ui';
import { t } from '../../../i18n';
import { ApiError, isAbort } from '../../../lib/api';
import { deleteUpload, getUploads, putChunk, startUpload, type Upload } from '../../../lib/datacenter';
import { explain } from '../../../lib/errors';
import { createStore, useStore } from '../../../lib/store';
import { pause, sendFile } from '../../../lib/upload';

export type SendState = 'queued' | 'sending' | 'waiting' | 'stopped' | 'failed';
/** A file this page is sending. It outlives the tab of the Data Center, but not the page:
 *  after a reload the browser has to be given the file again. */
export interface Sending {
  file: File;
  id: string | null;
  offset: number;
  state: SendState;
  error: unknown;
}
export const sendings = createStore<{ list: readonly Sending[]; finished: number }>({ list: [], finished: 0 });
export const useSendings = () => useStore(sendings, (s) => s.list);
export const useFinished = () => useStore(sendings, (s) => s.finished);

const patch = (file: File, p: Partial<Sending>) => sendings.set({ list: sendings.get().list.map((x) => (x.file === file ? { ...x, ...p } : x)) });
const drop = (file: File) => sendings.set({ list: sendings.get().list.filter((x) => x.file !== file) });
const find = (file: File) => sendings.get().list.find((x) => x.file === file);

let running: { file: File; ctl: AbortController } | null = null;

const leaving = (e: BeforeUnloadEvent) => e.preventDefault();
sendings.subscribe(() => {
  const busy = sendings.get().list.some((x) => x.state === 'sending' || x.state === 'waiting' || x.state === 'queued');
  (busy ? addEventListener : removeEventListener)('beforeunload', leaving);
});

export const sameFile = (u: { file: string; bytes: number }, f: File) => u.file === f.name && u.bytes === f.size;

export function send(files: readonly File[]) {
  const { list } = sendings.get();
  const fresh = files.filter((f) => !list.some((x) => sameFile({ file: x.file.name, bytes: x.file.size }, f)));
  sendings.set({ list: [...list, ...fresh.map((file): Sending => ({ file, id: null, offset: 0, state: 'queued', error: null }))] });
  // The same file chosen again means "go on".
  for (const x of list) if (files.some((f) => sameFile({ file: x.file.name, bytes: x.file.size }, f)) && (x.state === 'stopped' || x.state === 'failed')) patch(x.file, { state: 'queued', error: null });
  void next();
}
export function resume(file: File) {
  patch(file, { state: 'queued', error: null });
  void next();
}
export function stop(file: File) {
  patch(file, { state: 'stopped' });
  if (running?.file === file) running.ctl.abort();
}
export async function discard(file: File) {
  const id = find(file)?.id;
  stop(file);
  if (id) await deleteUpload(id).catch((e) => (e instanceof ApiError && e.status === 404 ? undefined : Promise.reject(e)));
  drop(file);
}

/** One file at a time: two would only share the same channel. */
async function next() {
  if (running) return;
  const item = sendings.get().list.find((x) => x.state === 'queued');
  if (!item) return;
  const { file } = item;
  const ctl = new AbortController();
  running = { file, ctl };
  patch(file, { state: 'sending' });
  try {
    const known: Upload = (await getUploads(ctl.signal)).find((u) => sameFile(u, file)) ?? (await startUpload(file.name, file.size));
    patch(file, { id: known.id, offset: known.offset });
    await sendFile(
      file,
      known.offset,
      {
        put: (offset, chunk, signal) => putChunk(known.id, offset, chunk, signal),
        offset: async (signal) => (await getUploads(signal)).find((u) => u.id === known.id)?.offset ?? null,
        wait: pause,
      },
      ({ offset, waiting }) => find(file)?.state !== 'stopped' && patch(file, { offset, state: waiting ? 'waiting' : 'sending' }),
      ctl.signal,
    );
    drop(file);
    sendings.set({ finished: sendings.get().finished + 1 });
    toast(t().admin.center.uploaded(file.name));
  } catch (error) {
    if (!isAbort(error) && !ctl.signal.aborted) {
      patch(file, { state: 'failed', error });
      toast(explain(error).title, { tone: 'error' });
    }
  }
  running = null;
  void next();
}
