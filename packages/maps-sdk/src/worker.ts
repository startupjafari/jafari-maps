// Decodes and prepares tiles away from the main thread.
interface Job {
  id: number;
  zoom: number;
  blob: ArrayBuffer;
}
interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  prepare_tile(zoom: number, blob: Uint8Array): Uint8Array;
}

const ready = (async () => {
  const glue = (await import('./wasm/prepare.js' as string)) as Glue;
  await glue.default({ module_or_path: new URL('./wasm/prepare_bg.wasm', import.meta.url) });
  return glue;
})();

const scope = self as unknown as {
  onmessage: ((e: MessageEvent<Job>) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
};

scope.onmessage = async ({ data: { id, zoom, blob } }) => {
  let glue: Glue;
  try {
    glue = await ready;
  } catch (e) {
    scope.postMessage({ id, fatal: String(e) });
    return;
  }
  try {
    const prepared = glue.prepare_tile(zoom, new Uint8Array(blob));
    scope.postMessage({ id, prepared, blob }, [prepared.buffer as ArrayBuffer, blob]);
  } catch (e) {
    scope.postMessage({ id, error: String(e) });
  }
};
