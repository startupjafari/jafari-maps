import { afterEach, describe, expect, it } from 'vitest';
import type { LngLat } from '@jafari/maps';
import { earsOf, keep, kept, ModelProblem, placed, prism, readGlb } from './land-model';

/** A GLB of one triangle with a node that moves it. */
function glb(change: (json: any) => void = () => {}, positions = [0, 0, 0, 2, 0, 0, 2, 4, 0]): ArrayBuffer {
  const json = {
    asset: { version: '2.0' }, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0, translation: [10, 5, 0] }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, material: 0 }] }], materials: [{ pbrMetallicRoughness: { baseColorFactor: [1, 0, 0, 1] } }],
    accessors: [{ bufferView: 0, componentType: 5126, count: positions.length / 3, type: 'VEC3' }], bufferViews: [{ buffer: 0, byteLength: positions.length * 4 }], buffers: [{ byteLength: positions.length * 4 }],
  };
  change(json);
  let text = JSON.stringify(json);
  text += ' '.repeat((4 - (text.length % 4)) % 4);
  const out = new ArrayBuffer(12 + 8 + text.length + 8 + positions.length * 4);
  const v = new DataView(out);
  [0x46546c67, 2, out.byteLength, text.length, 0x4e4f534a].forEach((x, i) => v.setUint32(i * 4, x, true));
  new Uint8Array(out).set(new TextEncoder().encode(text), 20);
  v.setUint32(20 + text.length, positions.length * 4, true);
  v.setUint32(24 + text.length, 0x004e4942, true);
  positions.forEach((x, i) => v.setFloat32(28 + text.length + i * 4, x, true));
  return out;
}

describe('a model from a file', () => {
  it('stands on the ground with its middle over the place', () => {
    const m = readGlb('house.glb', glb());
    expect(m).toMatchObject({ name: 'house', colors: ['#ff0000'], size: [2, 0, 4] });
    expect([...m.positions]).toEqual([-1, 0, 0, 1, 0, 0, 1, 0, 4]);
  });
  it('is turned with the clock and scaled', () => {
    const { coordinates, heights } = placed(readGlb('a.glb', glb()), [71, 51], 90, 2);
    // What looked to the east looks to the south.
    expect(coordinates[1]![1]).toBeCloseTo(51 - 2 / 111_195, 7);
    expect(coordinates[1]![0]).toBeCloseTo(71, 7);
    expect(heights).toEqual([0, 0, 8]);
  });
  it('is refused when anything in it is wrong', () => {
    const bad: ArrayBuffer[] = [
      new ArrayBuffer(4), new ArrayBuffer(100), glb((j) => (j.accessors[0].count = 1e9)), glb((j) => (j.bufferViews[0].byteOffset = -8)), glb((j) => (j.extensionsRequired = ['KHR_draco_mesh_compression'])),
      glb((j) => (j.nodes[0].children = [0])), glb((j) => (j.meshes[0].primitives[0].attributes = {})), glb((j) => (j.meshes = [])), glb(undefined, [0, 0, 0, NaN, 0, 0, 1, 1, 1]), glb().slice(0, -8),
    ];
    for (const b of bad) expect(() => readGlb('x.glb', b)).toThrow(ModelProblem);
  });
});

describe('a prism', () => {
  const corner: LngLat[] = [[0, 0], [3, 0], [3, 1], [1, 1], [1, 3], [0, 3]];
  const area = (t: LngLat[]) => ((t[1]![0] - t[0]![0]) * (t[2]![1] - t[0]![1]) - (t[1]![1] - t[0]![1]) * (t[2]![0] - t[0]![0])) / 2;
  it('has the roof of its footprint, whichever way that was drawn', () => {
    for (const ring of [corner, corner.toReversed()]) {
      const ears = earsOf(ring).map((t) => area(t.map((i) => ring[i]!)));
      expect(ears).toHaveLength(4);
      expect(ears.every((a) => a > 0)).toBe(true);
      expect(ears.reduce((a, b) => a + b)).toBeCloseTo(5);
      expect(prism(ring, 9).coordinates).toHaveLength((4 + 12) * 3);
    }
  });
});

describe('the project', () => {
  afterEach(() => localStorage.clear());
  it('is kept in the browser and checked when it is read', () => {
    keep({ points: [[1, 2], [3, 4], [5, 6]], height: 30 });
    expect(kept()).toEqual({ points: [[1, 2], [3, 4], [5, 6]], height: 30 });
    localStorage.setItem('jm.nano.house', '{"points":[[1,2],"x",[3]],"height":5}');
    expect(kept()).toBeNull();
    keep(null);
    expect(kept()).toBeNull();
  });
});
