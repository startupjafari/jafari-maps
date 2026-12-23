// Decodes and prepares tiles away from the main thread.
interface Job {
  id: number;
  /** Zoom plus 32 × kind, as the engine names tiles. */
  zoom: number;
  x: number;
  y: number;
  /** Zoom of the terrain tile behind contour lines. */
  source: number;
  blob: ArrayBuffer;
}
interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  prepare_tile(zoom: number, blob: Uint8Array): Uint8Array;
  prepare_terrain(z: number, x: number, y: number, blob: Uint8Array): Uint8Array;
  prepare_contours(z: number, x: number, y: number, source: number, blob: Uint8Array): Uint8Array;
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

scope.onmessage = async ({ data: { id, zoom, x, y, source, blob } }) => {
  let glue: Glue;
  try {
    glue = await ready;
  } catch (e) {
    scope.postMessage({ id, fatal: String(e) });
    return;
  }
  try {
    const data = new Uint8Array(blob);
    const z = zoom & 31;
    const kind = zoom >> 5;
    const prepared = kind === 0 ? glue.prepare_tile(z, data)
      : kind === 1 ? glue.prepare_terrain(z, x, y, data) : glue.prepare_contours(z, x, y, source, data);
    scope.postMessage({ id, prepared, blob }, [prepared.buffer as ArrayBuffer, blob]);
  } catch (e) {
    scope.postMessage({ id, error: String(e) });
  }
};
