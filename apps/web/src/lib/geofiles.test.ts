import { describe, expect, it } from 'vitest';
import { type FeatureCollection, FileError, LIMITS, parseGeoFile, writeGeoFile } from './geofiles';

const problem = (text: string) => {
  try {
    parseGeoFile(text);
  } catch (e) {
    return (e as FileError).code;
  }
};
const fc: FeatureCollection = {
  type: 'FeatureCollection',
  features: [
    { type: 'Feature', properties: { name: 'Көк <төбе> & "мұнара"' }, geometry: { type: 'Point', coordinates: [76.976, 43.233] } },
    { type: 'Feature', properties: {}, geometry: { type: 'LineString', coordinates: [[76.9, 43.2], [77, 43.3]] } },
    {
      type: 'Feature',
      properties: { name: 'Area' },
      geometry: { type: 'Polygon', coordinates: [[[0, 0], [4, 0], [4, 4], [0, 0]], [[1, 0.5], [2, 0.5], [2, 1], [1, 0.5]]] },
    },
  ],
};

describe('reading', () => {
  it('flattens every GeoJSON geometry', () => {
    const geometries = [
      { type: 'MultiPoint', coordinates: [[1, 2], [3, 4, 100]] },
      { type: 'MultiLineString', coordinates: [[[1, 2], [3, 4]]] },
      { type: 'MultiPolygon', coordinates: [[[[0, 0], [1, 0], [1, 1]]]] },
    ];
    const got = parseGeoFile(JSON.stringify({ type: 'Feature', properties: { name: 'x' }, geometry: { type: 'GeometryCollection', geometries } }));
    expect(got.features.map((f) => f.geometry.type)).toEqual(['Point', 'Point', 'LineString', 'Polygon']);
    expect(got.features[3]?.geometry.coordinates).toEqual([[[0, 0], [1, 0], [1, 1], [0, 0]]]);
    expect(got.features[1]).toMatchObject({ properties: { name: 'x' }, geometry: { coordinates: [3, 4] } });
  });
  it('keeps the numbers of a GeoJSON, and no other properties', () => {
    const properties = { name: 'Алматы — Астана', weight: 1250.5, tons: -3, note: '12', deep: { a: 1 }, 'stroke-width': 4, big: 1e400, '': 1, ['k'.repeat(65)]: 1 };
    const [f] = parseGeoFile(JSON.stringify({ type: 'Feature', properties, geometry: { type: 'LineString', coordinates: [[76.9, 43.2], [71.4, 51.1]] } })).features;
    expect(f!.properties).toEqual({ name: 'Алматы — Астана', weight: 1250.5, tons: -3 });
    const many = Object.fromEntries(Array.from({ length: 100 }, (_, i) => [`p${i}`, i]));
    expect(Object.keys(parseGeoFile(JSON.stringify({ type: 'Feature', properties: many, geometry: { type: 'Point', coordinates: [1, 2] } })).features[0]!.properties)).toHaveLength(LIMITS.numbers);
  });
  it('reads GPX and KML with namespaces and CDATA', () => {
    const gpx = `<?xml version="1.0"?><gpx xmlns="http://www.topografix.com/GPX/1/1"><wpt lat="43.2" lon="76.9"><name>A</name></wpt>
      <trk><name>T</name><trkseg><trkpt lat="1" lon="2"/><trkpt lat="3" lon="4"/></trkseg><trkseg><trkpt lat="1" lon="2"/></trkseg></trk></gpx>`;
    expect(parseGeoFile(gpx).features.map((f) => [f.properties.name, f.geometry.type])).toEqual([['A', 'Point'], ['T', 'LineString']]);
    const kml = `<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>D</name><Placemark><name><![CDATA[<b>P</b>]]></name><Point><coordinates> 76.9,43.2,900 </coordinates></Point></Placemark></Document></kml>`;
    expect(parseGeoFile(kml).features).toEqual([{ type: 'Feature', properties: { name: '<b>P</b>' }, geometry: { type: 'Point', coordinates: [76.9, 43.2] } }]);
  });
  it('refuses entities before the XML parser sees them', () => {
    expect(problem('<!DOCTYPE x [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]><kml>&b;</kml>')).toBe('broken');
  });
  it.each([
    ['', 'format'],
    ['PK\u0003\u0004', 'format'],
    ['<html/>', 'format'],
    ['{"type":', 'broken'],
    ['{"type":"Topology"}', 'broken'],
    ['<gpx><wpt></gpx>', 'broken'],
    ['{"type":"FeatureCollection","features":[]}', 'empty'],
    ['{"type":"Point","coordinates":[500,1]}', 'coordinates'],
    ['{"type":"Point","coordinates":["","1"]}', 'coordinates'],
    ['{"type":"Point","coordinates":[null,1]}', 'coordinates'],
    ['<gpx><wpt lat="43"/></gpx>', 'coordinates'],
  ])('names the problem of %j', (text, code) => expect(problem(text)).toBe(code));
  it('limits points and nesting', () => {
    const many = JSON.stringify({ type: 'MultiPoint', coordinates: Array(LIMITS.points + 1).fill([1, 2]) });
    expect(problem(many)).toBe('too_many');
    let deep: unknown = { type: 'Point', coordinates: [1, 2] };
    for (let i = 0; i < 40; i++) deep = { type: 'GeometryCollection', geometries: [deep] };
    expect(problem(JSON.stringify(deep))).toBe('broken');
  });
});

describe('writing', () => {
  it('KML and GeoJSON come back unchanged', () => {
    expect(parseGeoFile(writeGeoFile(fc, 'kml', 'a & b'))).toEqual(fc);
    expect(parseGeoFile(writeGeoFile(fc, 'geojson', ''))).toEqual(fc);
  });
  it('GPX keeps names and turns rings into tracks', () => {
    const got = parseGeoFile(writeGeoFile(fc, 'gpx', '\u0001 <t>'));
    expect(got.features[0]).toEqual(fc.features[0]);
    expect(got.features.filter((f) => f.geometry.type === 'LineString')).toHaveLength(3);
  });
});
