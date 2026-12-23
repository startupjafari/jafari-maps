import type { Bounds } from '@jafari/maps';
import type { LayerMarks } from '../../lib/catalog';

export interface View {
  bbox: Bounds;
  /** Whole: the server groups by zoom steps, and between them the picture is the same. */
  zoom: number;
}
interface Entry extends View {
  key: string;
  marks: LayerMarks;
}

const LAT = 85.0511;
const covers = (a: Bounds, b: Bounds) => a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3];

/** The window with a margin on every side: a small move stays inside of what is loaded. */
export function widen([w, s, e, n]: Bounds, margin = 0.3): Bounds {
  const [dx, dy] = [(e - w) * margin, (n - s) * margin];
  return [Math.max(-180, w - dx), Math.max(-LAT, s - dy), Math.min(180, e + dx), Math.min(LAT, n + dy)];
}

/** Answers of the server, one entry for a layer in a window. The oldest go first. */
export class MarkCache {
  #entries: Entry[] = [];
  constructor(private readonly limit = 96) {}

  /** `key` names the layer, its version, subcategories and filter: another version is another key. */
  find(key: string, view: View): LayerMarks | null {
    const i = this.#entries.findIndex((e) => e.key === key && e.zoom === view.zoom && covers(e.bbox, view.bbox));
    if (i < 0) return null;
    const [entry] = this.#entries.splice(i, 1);
    this.#entries.push(entry!);
    return entry!.marks;
  }

  put(key: string, view: View, marks: LayerMarks) {
    this.#entries = this.#entries.filter((e) => !(e.key === key && e.zoom === view.zoom && covers(view.bbox, e.bbox)));
    this.#entries.push({ key, ...view, marks });
    if (this.#entries.length > this.limit) this.#entries.shift();
  }

  clear() {
    this.#entries = [];
  }
}
