// Decodes and prepares tiles away from the main thread.
interface Job {
  id: number;
  /** Zoom plus 32 × kind plus 128 × frame, as the engine names tiles; kind 3 is an image file. */
  zoom: number;
  /** Below 0 for the picture of a whole world. */
  x: number;
  y: number;
  /** Zoom of the terrain tile behind contour lines. */
  source: number;
  /** Of another body than the Earth, or 0. */
  radius: number;
  blob: ArrayBuffer;
}
interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  prepare_tile(zoom: number, blob: Uint8Array): Uint8Array;
  prepare_terrain(z: number, x: number, y: number, radius: number, blob: Uint8Array): Uint8Array;
  prepare_contours(z: number, x: number, y: number, source: number, blob: Uint8Array): Uint8Array;
}

async function load(): Promise<Glue> {
  const glue = (await import('./wasm/prepare.js' as string)) as Glue;
  await glue.default({ module_or_path: new URL('./wasm/prepare_bg.wasm', import.meta.url) });
  return glue;
}

let loading: Promise<Glue> | undefined;
/** A failed download is told to the tile that waits for it, and the next tile tries again. */
function ready(): Promise<Glue> {
  if (!loading) {
    loading = load();
    loading.catch(() => (loading = undefined));
  }
  return loading;
}
// Ahead of the first tile.
void ready();

const scope = self as unknown as {
  onmessage: ((e: MessageEvent<Job>) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
};

/** Pixels of an image file; the engine takes squares only, and pictures of a whole world. */
async function picture(blob: ArrayBuffer, world: boolean): Promise<Uint8Array> {
  const image = await createImageBitmap(new Blob([blob]), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
  try {
    const { width, height } = image;
    if (world ? width !== 2 * height || width > 2048 : width !== height || width > 1024) throw new Error(`a picture of ${width} × ${height}`);
    const pen = new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true })!;
    pen.drawImage(image, 0, 0);
    return new Uint8Array(pen.getImageData(0, 0, width, height).data.buffer);
  } finally {
    image.close();
  }
}

scope.onmessage = async ({ data: { id, zoom, x, y, source, radius, blob } }) => {
  if (((zoom >> 5) & 3) === 3) {
    try {
      const prepared = await picture(blob, x < 0);
      scope.postMessage({ id, prepared, blob }, [prepared.buffer as ArrayBuffer, blob]);
    } catch (e) {
      scope.postMessage({ id, error: String(e) });
    }
    return;
  }
  let glue: Glue;
  try {
    glue = await ready();
  } catch (e) {
    scope.postMessage({ id, fatal: String(e) });
    return;
  }
  try {
    const data = new Uint8Array(blob);
    const z = zoom & 31;
    const kind = (zoom >> 5) & 3;
    const prepared = kind === 0 ? glue.prepare_tile(z, data)
      : kind === 1 ? glue.prepare_terrain(z, x, y, radius, data) : glue.prepare_contours(z, x, y, source, data);
    scope.postMessage({ id, prepared, blob }, [prepared.buffer as ArrayBuffer, blob]);
  } catch (e) {
    scope.postMessage({ id, error: String(e) });
  }
};
