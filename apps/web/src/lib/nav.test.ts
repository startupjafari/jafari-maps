import { describe, expect, it } from 'vitest';
import { EMPTY, type Nav, nav, parse, serialize } from './nav';

const round = (n: Partial<Nav>) => parse(serialize({ ...EMPTY, ...n }));

describe('links', () => {
  it('follow the address before anything is rendered', () => {
    history.replaceState(null, '', '#p=view');
    dispatchEvent(new PopStateEvent('popstate'));
    expect(nav.get().panel).toBe('view');
    history.replaceState(null, '', location.pathname);
    dispatchEvent(new PopStateEvent('popstate'));
    expect(nav.get().panel).toBeNull();
  });
  it('restore camera, object and route', () => {
    const camera = { center: [76.8897, 43.2389] as [number, number], zoom: 14.25, bearing: 30, pitch: 45 };
    expect(round({ camera, panel: 'object', object: 'w123' })).toMatchObject({ camera, panel: 'object', object: 'w123' });
    const via: Nav['via'] = [[76.9, 43.2], null, [77, 43.3]];
    expect(round({ panel: 'route', via, profile: 'foot', avoid: ['ferry'], alt: 1 })).toMatchObject({ panel: 'route', via, profile: 'foot', avoid: ['ferry'], alt: 1 });
    expect(round({ panel: 'here', here: [76.9, 43.2] }).here).toEqual([76.9, 43.2]);
    expect(round({ panel: 'search', q: 'кафе & бар' }).q).toBe('кафе & бар');
  });
  it('carry the truck, and drop sizes no truck has', () => {
    const vehicle = { height: 3.8, weight: 12, hazmat: true };
    expect(serialize({ ...EMPTY, panel: 'route', profile: 'truck', vehicle })).toBe('#p=route&by=truck&truck=3.8,,,12,,1');
    expect(round({ panel: 'route', profile: 'truck', vehicle }).vehicle).toEqual(vehicle);
    expect(serialize({ ...EMPTY, panel: 'route', vehicle })).toBe('#p=route');
    expect(parse('#by=truck&truck=99,-1,x,40').vehicle).toEqual({ weight: 40 });
  });
  it('keep the route out of the address when it is not open', () => {
    expect(serialize({ ...EMPTY, panel: 'view', via: [[1, 2], [3, 4]] })).toBe('#p=view');
  });
  it('open a data source in the administration, and the updates by their old name', () => {
    expect(round({ admin: 'sources', source: 'usgs-earthquakes' })).toMatchObject({ admin: 'sources', source: 'usgs-earthquakes' });
    expect(parse('#admin=users&src=usgs').source).toBeNull();
    expect(parse('#admin=sources&src=../x').source).toBeNull();
    expect(parse('#admin=data').admin).toBe('updates');
  });
  it('carry layers with their subcategories, and what is hidden of the map', () => {
    const layers = { education: ['school', 'college'], banks: true, water: false } as const;
    expect(serialize({ ...EMPTY, panel: 'layers', layers })).toBe('#l=education:school.college,banks,-water&p=layers');
    expect(round({ layers }).layers).toEqual(layers);
    expect(round({ layers, panel: 'route' }).layers).toEqual(layers);
  });
  it('carry a territory of the statistics with its map', () => {
    const layers = { stat: ['density', 'y2024', 'district'] } as const;
    const text = '#l=stat:density.y2024.district&p=stats&area=110000000';
    expect(serialize({ ...EMPTY, panel: 'stats', layers, area: '110000000' })).toBe(text);
    expect(parse(text)).toMatchObject({ panel: 'stats', area: '110000000', layers });
    expect(serialize({ ...EMPTY, area: '110000000' })).toBe('');
    expect(parse('#p=stats&area=../x').area).toBeNull();
  });
  it('carry the style and the divider', () => {
    const look = { style: 'tactical', compare: 0.425 } as const;
    expect(serialize({ ...EMPTY, ...look })).toBe('#st=tactical&cmp=0.425');
    expect(round(look)).toMatchObject(look);
    expect(round({ compare: 0 }).compare).toBe(0);
    const halves = [{ layer: 'hls', day: '2014-07-03' }, { layer: 'sentinel-2', day: '2026-07-10' }] as const;
    expect(serialize({ ...EMPTY, compare: 0.5, halves })).toBe('#cmp=0.5,hls/2014-07-03,sentinel-2/2026-07-10');
    expect(round({ compare: 0.5, halves }).halves).toEqual(halves);
    for (const x of ['hls/2014-07-03', 'hls/2014-07-03,hls/2014-13-40', '../hls/2014-07-03,hls/2014-07-03', 'a/2014-07-03,b/2014-07-03,c/2014-07-03']) expect(parse(`#cmp=0.5,${x}`)).toMatchObject({ compare: 0.5, halves: null });
    for (const x of ['#st=noir&cmp=2', '#st=constructor&cmp=1.5', '#t=0001-01-01T00:00Z&cmp=-0.1']) expect(parse(x)).toMatchObject({ style: null, compare: null });
  });
  it('open the tour and nothing unknown', () => {
    expect(parse('#p=nonsense').panel).toBeNull();
    expect(parse('#p=tour').panel).toBe('tour');
  });
  it('carry what is counted by cells, with its own layers', () => {
    const hexes: Nav['hexes'] = { look: 'columns', measure: 'per_thousand', layers: { education: ['school'], food: true } };
    expect(serialize({ ...EMPTY, panel: 'analytics', layers: { health: true }, hexes })).toBe('#l=health&an=columns.per_thousand&al=education:school,food&p=analytics');
    expect(round({ hexes }).hexes).toEqual(hexes);
    expect(parse('#an=heat.count&al=-water,shops').hexes).toEqual({ look: 'heat', measure: 'count', layers: { shops: true } });
    for (const x of ['#an=cells', '#an=pie.count', '#an=cells.wealth', '#an=constructor.count', '#al=food']) expect(parse(x).hexes).toBeNull();
  });
  it('open the Data Hub', () => expect(round({ admin: 'hub' }).admin).toBe('hub'));
  it('keep the situation centre beside any panel', () => {
    expect(parse('#p=command')).toMatchObject({ panel: 'command', events: true });
    expect(parse('#ev=1&p=layers')).toMatchObject({ panel: 'layers', events: true });
    expect(serialize({ ...EMPTY, events: true, panel: 'layers' })).toBe('#ev=1&p=layers');
    expect(parse('#p=layers').events).toBe(false);
  });
  it('take no more layers than the server answers for, and no nonsense', () => {
    expect(Object.keys(parse(`#l=${Array.from({ length: 40 }, (_, i) => `l${i}`).join(',')}`).layers)).toHaveLength(12);
    expect(parse('#l=,,a:,b:../x,<c>,__proto__,a,-,-d:e').layers).toEqual({ a: true, b: true, d: false });
  });
  it('open an object of a source whatever its id is', () => {
    const thing = { source: 'usgs-earthquakes', id: 'us/7000 абв&x=1' };
    expect(round({ panel: 'thing', thing })).toMatchObject({ panel: 'thing', thing });
    expect(parse('#so=usgs/us7000').panel).toBe('thing');
    expect(parse('#p=thing&so=usgs').panel).toBeNull();
  });
  it('open the panel of a subject given without one', () => {
    expect(parse('#o=n42').panel).toBe('object');
    expect(parse('#via=43.2,76.9;43.3,77').panel).toBe('route');
  });
  it.each([
    '#at=999,999,3', '#at=a,b,c', '#o=<script>', '#o=n1;DROP', '#p=object', '#p=here&here=1', '#p=nope', '#via=x;y;z', '#%E0%A4%A', '#alt=-5&by=rocket&no=x&admin=root',
  ])('ignore nonsense: %s', (hash) => {
    const n = parse(hash);
    expect(n).toMatchObject({ camera: null, object: null, here: null, profile: 'car', avoid: [], alt: 0, admin: null });
    expect(['route', null]).toContain(n.panel);
  });
  it('clamp what the engine cannot take', () => {
    expect(parse('#at=43,76,99,-90,200').camera).toEqual({ center: [76, 43], zoom: 22, bearing: 270, pitch: 70 });
    expect(parse(`#via=${Array(100).fill('43,76').join(';')}`).via).toHaveLength(25);
  });
});
