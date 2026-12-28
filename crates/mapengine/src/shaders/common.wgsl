// Jafari Map Engine shaders. Local space: pixels from the camera centre,
// x east, y south, z up. See camera.rs for the same formulas in f64.

struct Globals {
    matrix: mat4x4f,
    // Eye position, distance to the centre.
    eye: vec4f,
    // Globe share, sphere radius, world size, centre y.
    globe: vec4f,
    // sin lat, cos lat, device pixels per pixel, building growth.
    misc: vec4f,
    // Width, height, screen position of the centre.
    screen: vec4f,
    // sin/cos pitch, sin/cos bearing.
    angles: vec4f,
    land: vec4f,
    sky: vec4f,
    space: vec4f,
    glow: vec4f,
    graticule: vec4f,
    wall: vec4f,
    // Pixels per metre, longitude of the centre, 1 on the dark theme; 1 = not the Earth but an exact sphere, see
    // `turned`, 2 = the same, and only what the tiles of the other frame cannot show is drawn, see `beyond`.
    more: vec4f,
    // Colour beyond the northern edge of the Mercator world.
    cap: vec4f,
    // Height of the centre above the sea, pixels per metre of ground height,
    // exaggeration of shaded slopes, strength of the shade.
    relief: vec4f,
    // Direction to the light, strength of the colours of slopes.
    light: vec4f,
    // Slopes away from the light and towards it.
    shade: vec4f,
    gleam: vec4f,
    // Growth of the view depth per pixel; w = 1 while the flat map is drawn
    // into the slices that will cover the surface.
    flat_map: vec4f,
    // Left edge, 1 / width, far edge, 1 / depth of every slice.
    slices: array<vec4f, 4>,
    // Where one slice ends and the next one begins.
    splits: vec4f,
    // Direction to the Sun from the centre, axes of the local space; strength
    // of the daylight there.
    sun: vec4f,
    // The same in axes of the Earth: x to 0 N 0 E, y to 0 N 90 E, z to the
    // North Pole; sine of the depth of twilight, 0 = no Sun, even light.
    sun_globe: vec4f,
    // Seconds of the background, profile (0..2), strength of the sunlight that throws shadows (0: no shadows), the rest is free.
    time: vec4f,
}

struct Row {
    ink: vec4f,
    casing: vec4f,
    size: vec4f,
}

struct Draw {
    offset: vec2f,
    scale: f32,
    // Of a picture.
    opacity: f32,
    clip: vec4f,
    // Place of the tile corner in the terrain tile or picture, share of it
    // per tile unit, drop of the skirt; negative when there is no terrain tile.
    // Of a picture: the last one is 1 / width of its soft edge, tile units.
    relief: vec4f,
    // Bounds of a picture layer in units of this tile.
    bounds: vec4f,
    // Colours of the poles of a picture; negative when it ends with its tiles.
    poles: array<vec4f, 2>,
}

// Filled in from the style table by shaders.rs.
const ROWS: u32 = ROW_COUNT;
const PI: f32 = 3.14159265;
const TAU: f32 = 6.2831853;
const FAR: f32 = 5.0;

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<uniform> rows: array<Row, ROWS>;
@group(0) @binding(2) var<uniform> draw: Draw;
@group(0) @binding(3) var atlas: texture_2d<f32>;
@group(0) @binding(4) var smooth_sampler: sampler;

struct Placed {
    clip: vec4f,
    facing: f32,
}

// sin and sinh keep all their digits for small angles only as series.
fn sine(x: f32) -> f32 {
    let y = x * x;
    return select(sin(x), x * (1.0 - y / 6.0 * (1.0 - y / 20.0 * (1.0 - y / 42.0))), abs(x) < 0.5);
}

fn sine_h(x: f32) -> f32 {
    let y = x * x;
    return select(sinh(x), x * (1.0 + y / 6.0 * (1.0 + y / 20.0 * (1.0 + y / 42.0))), abs(x) < 0.5);
}

// Where a place of the plane is on an exact sphere of radius 1, relative to the centre of the map: right at any zoom,
// because no two nearly equal numbers are subtracted.
struct Turned {
    at: vec3f,
    // To the east and to the south there.
    east: vec3f,
    south: vec3f,
}

fn turned(p: vec2f) -> Turned {
    let u = p.x / g.globe.z * TAU;
    let v = p.y / g.globe.z * TAU;
    let sv = sine_h(v / 2.0);
    let ch = 1.0 + 2.0 * sv * sv;
    let t = 2.0 * sv * sqrt(1.0 + sv * sv) / ch;
    let su = sine(u / 2.0);
    let sin_u = 2.0 * su * cos(u / 2.0);
    let cos_u = 1.0 - 2.0 * su * su;
    let s0 = g.misc.x;
    let c0 = g.misc.y;
    let k = 2.0 * (sv * sv + su * su) / ch;
    // 1 - s0 * t; near a pole both are almost 1.
    let less = exp(-abs(v)) / ch;
    let d = select(1.0 - s0 * t, c0 * c0 / (1.0 + abs(s0)) + abs(s0) * less, s0 * t > 0.0);
    let sin_lat = (s0 - t) / d;
    let cos_lat = c0 / (ch * d);
    return Turned(
        vec3f(cos_lat * sin_u, -c0 * (s0 * k - t) / d, -c0 * c0 * k / d),
        vec3f(cos_u, -s0 * sin_u, -c0 * sin_u),
        vec3f(sin_lat * sin_u, c0 * cos_lat + s0 * sin_lat * cos_u, c0 * sin_lat * cos_u - s0 * cos_lat));
}

// The circles around the poles that Mercator tiles leave out, a pixel wider: in every frame they are where two others
// have their equator, at 0 and at 180 degrees.
fn beyond(p: vec2f) -> bool {
    let t = PI * (1.0 - 2.0 * (g.globe.w + p.y / g.globe.z));
    return abs(cos(g.more.y + p.x / g.globe.z * TAU)) / cosh(t) > cos(0.08638 + 0.75 / g.globe.y);
}

fn place(p: vec2f, h: f32) -> Placed {
    var q = vec3f(p, h);
    var facing = 1.0;
    if g.more.w > 0.0 && g.globe.x > 0.0 {
        let at = turned(p).at;
        let n = vec3f(at.xy, 1.0 + at.z);
        q = mix(q, at * g.globe.y + n * h, g.globe.x);
        facing = dot(mix(vec3f(0.0, 0.0, 1.0), n, g.globe.x), g.eye.xyz - q) / g.eye.w;
    } else if g.globe.x > 0.0 {
        let lon = p.x / g.globe.z * TAU;
        let t = PI * (1.0 - 2.0 * (g.globe.w + p.y / g.globe.z));
        let s = tanh(t);
        let c = 1.0 / cosh(t);
        let n = vec3f(c * sin(lon), -(g.misc.y * s - g.misc.x * c * cos(lon)), g.misc.x * s + g.misc.y * c * cos(lon));
        let r = g.globe.y;
        q = mix(q, n * (r + h) - vec3f(0.0, 0.0, r), g.globe.x);
        facing = dot(mix(vec3f(0.0, 0.0, 1.0), n, g.globe.x), g.eye.xyz - q) / g.eye.w;
    }
    return Placed(g.matrix * vec4f(q, 1.0), facing);
}

// From the eye through a place of the screen, of unit length along the view axis.
fn sight(screen: vec2f) -> vec3f {
    let d = g.eye.w;
    let u = (screen.x - g.screen.z) / d;
    let v = -(screen.y - g.screen.w) / d;
    let f = v * g.angles.y + g.angles.x;
    return vec3f(u * g.angles.w + f * g.angles.z, u * g.angles.z - f * g.angles.w, v * g.angles.x - g.angles.y);
}

// Light of the Sun by the sine of its height: 1 in the day, 0 in the night; without a Sun it is always day.
fn day(height: f32) -> f32 {
    if g.sun_globe.w <= 0.0 {
        return 1.0;
    }
    return smoothstep(-g.sun_globe.w, 0.0, height);
}

// The same at a place of the ground.
fn daylight(p: vec2f) -> f32 {
    let lon = p.x / g.globe.z * TAU;
    let t = PI * (1.0 - 2.0 * (g.globe.w + p.y / g.globe.z));
    let s = tanh(t);
    let c = 1.0 / cosh(t);
    let n = vec3f(c * sin(lon), -(g.misc.y * s - g.misc.x * c * cos(lon)), g.misc.x * s + g.misc.y * c * cos(lon));
    return day(dot(n, g.sun.xyz));
}

// What the ground loses of its colour in the night. A street map must stay readable, the globe should look like one.
fn dimmed(light: f32) -> f32 {
    return (1.0 - light) * mix(0.45, 0.76, g.globe.x);
}

fn haze(color: vec3f, w: f32) -> vec3f {
    if g.flat_map.w > 0.0 {
        return color;
    }
    let k = smoothstep(FAR * 0.55, FAR * 0.98, w / g.eye.w) * (1.0 - g.globe.x);
    return mix(color, g.sky.rgb, k);
}

const NOWHERE = vec4f(2.0, 2.0, 2.0, 1.0);

// Tiles that meet on the centre of a pixel round their own places of it: both could say it belongs to the other, and
// the background would show as a line. So a tile ends a small part of a pixel later than the next one begins.
// A translucent colour laid twice shows as well: there the part is as small as the error of an exact rasterizer.
// `pixel` is fwidth(p), which has to be taken before any branch.
fn outside(p: vec2f, pixel: vec2f, opacity: f32) -> bool {
    let end = draw.clip.zw + pixel * select(1.0 / 256.0, 1.0 / 16.0, opacity >= 1.0);
    if g.more.w > 1.5 && !beyond(draw.offset + p * draw.scale) {
        return true;
    }
    return p.x < draw.clip.x || p.y < draw.clip.y || p.x >= end.x || p.y >= end.y;
}

fn corner(i: u32) -> vec2f {
    let q = array<vec2f, 6>(vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0));
    return q[i];
}

// Distance to a segment with round ends and the width of a pixel there.
fn capsule(at: vec2f, len: f32) -> vec2f {
    let gx = length(vec2f(dpdx(at.x), dpdy(at.x)));
    let gy = length(vec2f(dpdx(at.y), dpdy(at.y)));
    let d = vec2f(max(max(-at.x, at.x - len), 0.0), abs(at.y));
    let l = length(d);
    let n = select(vec2f(0.0, 1.0), d / max(l, 1e-6), l > 1e-6);
    return vec2f(l, max(length(n * vec2f(gx, gy)), 1e-4));
}
