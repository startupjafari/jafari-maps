import { describe, expect, it } from 'vitest';
import { EMPTY, type Nav, parse, serialize } from './nav';

const round = (n: Partial<Nav>) => parse(serialize({ ...EMPTY, ...n }));

describe('links', () => {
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
