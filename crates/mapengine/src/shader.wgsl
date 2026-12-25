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
    // Pixels per metre, longitude of the centre, atlas size.
    more: vec4f,
    // Colour beyond the northern edge of the Mercator world.
    cap: vec4f,
    // Height of the centre above the sea, pixels per metre of ground height,
    // exaggeration of shaded slopes, strength of the shade.
    relief: vec4f,
    // Direction to the light.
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
}

// Filled in from the style table by render.rs.
const ROWS: u32 = ROW_COUNT;
const PI: f32 = 3.14159265;
const TAU: f32 = 6.2831853;
const FAR: f32 = 5.0;

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<uniform> rows: array<Row, ROWS>;
@group(0) @binding(2) var<uniform> draw: Draw;
@group(0) @binding(3) var atlas: texture_2d<f32>;
@group(0) @binding(4) var smooth_sampler: sampler;
@group(1) @binding(0) var slopes: texture_2d<f32>;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var heights: texture_2d<f32>;
@group(2) @binding(0) var flat_layers: texture_2d_array<f32>;

struct Placed {
    clip: vec4f,
    facing: f32,
}

fn place(p: vec2f, h: f32) -> Placed {
    var q = vec3f(p, h);
    var facing = 1.0;
    if g.globe.x > 0.0 {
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
    return p.x < draw.clip.x || p.y < draw.clip.y || p.x >= end.x || p.y >= end.y;
}

// ------------------------------------------------------------- background --

struct BackOut {
    @builtin(position) clip: vec4f,
    @location(0) screen: vec2f,
}

@vertex
fn vs_back(@builtin(vertex_index) i: u32) -> BackOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return BackOut(vec4f(p * 2.0 - 1.0, 1.0, 1.0), vec2f(p.x, 1.0 - p.y) * g.screen.xy);
}

@fragment
fn fs_back(in: BackOut) -> @location(0) vec4f {
    let d = g.eye.w;
    let u = (in.screen.x - g.screen.z) / d;
    let v = -(in.screen.y - g.screen.w) / d;
    let f = v * g.angles.y + g.angles.x;
    let ray = vec3f(u * g.angles.w + f * g.angles.z, u * g.angles.z - f * g.angles.w, v * g.angles.x - g.angles.y);
    // The ray has unit length along the view axis, so t is the depth.
    let t = select(1e6, -g.eye.z / ray.z, ray.z < -1e-3);
    let plane = haze(g.land.rgb, min(t, 1e6));
    if g.globe.x <= 0.0 {
        return vec4f(plane, 1.0);
    }
    let r = g.globe.y;
    let o = g.eye.xyz + vec3f(0.0, 0.0, r);
    let a = dot(ray, ray);
    let b = dot(o, ray);
    // Closest approach of the ray to the centre of the sphere.
    let near = sqrt(max(dot(o, o) - b * b / a, 0.0));
    let limb = near - r;
    let edge = max(fwidth(near), 1e-3);
    let height = length(o) - r;
    let glow = exp(-max(limb, 0.0) / (r * 0.045)) * 0.55 + exp(-max(limb, 0.0) / (r * 0.012)) * 0.35;
    let outer = mix(g.space.rgb, g.glow.rgb, clamp(glow, 0.0, 1.0) * g.glow.a);
    let disc = max(b * b - a * (dot(o, o) - r * r), 0.0);
    let n = (o + ray * (-b - sqrt(disc)) / a) / r;
    let sin_lat = clamp(g.misc.y * -n.y + g.misc.x * n.z, -1.0, 1.0);
    let lat = asin(sin_lat);
    let lon = atan2(n.x, g.misc.y * n.z - g.misc.x * -n.y) + g.more.y;
    let cell = PI / 12.0;
    let grid = abs(fract(vec2f(lon, lat) / cell - 0.5) - 0.5) * cell;
    // Width on the sphere: meridians converge towards the poles.
    let px = max(edge / r, 1e-6) / max(abs(dot(n, normalize(-ray))), 0.15);
    let line = max(1.0 - grid.y / px, (1.0 - grid.x * cos(lat) / px) * step(abs(lat), 1.44));
    var ball = mix(g.land.rgb, g.graticule.rgb, clamp(line, 0.0, 1.0) * 0.9);
    ball = mix(ball, g.cap.rgb, step(1.4844, lat));
    let rim = 1.0 - clamp(-limb / (r * 0.12), 0.0, 1.0);
    ball = mix(ball, g.glow.rgb, rim * rim * 0.22 * g.glow.a);
    let globe = mix(ball, outer, clamp(limb / edge + 0.5, 0.0, 1.0));
    return vec4f(mix(plane, globe, g.globe.x), 1.0);
}

// ------------------------------------------------------------------ areas --

struct AreaOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    @location(1) @interpolate(flat, either) color: vec4f,
    @location(2) depth: vec2f,
}

@vertex
fn vs_area(@location(0) pos: vec2i, @location(1) row: vec2u) -> AreaOut {
    let p = vec2f(pos);
    let color = rows[min(row.x, ROWS - 1u)].ink;
    let at = place(draw.offset + p * draw.scale, 0.0);
    return AreaOut(select(NOWHERE, at.clip, color.a > 0.0), p, color, vec2f(at.clip.w, at.facing));
}

@vertex
fn vs_user_area(@location(0) pos: vec2f, @location(1) color: vec4f) -> AreaOut {
    let at = place(draw.offset + pos * draw.scale, 0.0);
    return AreaOut(at.clip, vec2f(0.0), color, vec2f(at.clip.w, at.facing));
}

@fragment
fn fs_area(in: AreaOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    if outside(in.tile, pixel, in.color.a) || in.depth.y < 0.0 {
        discard;
    }
    return vec4f(haze(in.color.rgb, in.depth.x), in.color.a);
}

// ------------------------------------------------------------------ lines --

struct LineOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    // Along and across the segment, view depth, facing.
    @location(1) at: vec4f,
    @location(2) @interpolate(flat, either) color: vec4f,
    // Length, half width, dash, gap.
    @location(3) @interpolate(flat, either) size: vec4f,
    @location(4) @interpolate(flat, either) flags: u32,
    @location(5) @interpolate(flat, either) start: f32,
    @location(6) @interpolate(flat, either) mark: vec4f,
}

fn corner(i: u32) -> vec2f {
    let q = array<vec2f, 6>(vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0));
    return q[i];
}

fn line(i: u32, a_unit: vec2f, b_unit: vec2f, row_flags: vec2u, start: f32, casing: bool) -> LineOut {
    var out: LineOut;
    out.clip = NOWHERE;
    let row = rows[min(row_flags.x, ROWS - 1u)];
    var color = row.ink;
    var width = row.size.x;
    // A gap without dashes marks a translucent class, see style.rs.
    let whole = row.size.z <= 0.0 && row.size.w > 0.0;
    if casing {
        color = row.casing;
        width += 2.0 * row.size.y;
        if row.size.y <= 0.0 {
            return out;
        }
    }
    if color.a <= 0.0 || width <= 0.0 {
        return out;
    }
    let a = draw.offset + a_unit * draw.scale;
    let b = draw.offset + b_unit * draw.scale;
    let len = max(distance(a, b), 1e-4);
    let dir = (b - a) / len;
    let c = corner(i);
    // One device pixel measured on the ground at this end.
    let px = max(place(mix(a, b, c.x), 0.0).clip.w / g.eye.w, 0.2) / g.misc.z;
    // Hairlines keep a full pixel and lose opacity instead.
    let thin = min(width / px, 1.0);
    let half = max(width, px) / 2.0;
    let reach = half + px * 1.5;
    let along = mix(-reach, len + reach, c.x);
    let across = c.y * reach;
    let p = a + dir * along + vec2f(-dir.y, dir.x) * across;
    let at = place(p, 0.0);
    out.clip = at.clip;
    out.tile = (p - draw.offset) / draw.scale;
    out.at = vec4f(along, across, at.clip.w, at.facing);
    out.color = vec4f(color.rgb, color.a * thin);
    out.size = vec4f(len, half, select(row.size.zw, vec2f(0.0), casing));
    out.flags = row_flags.y | select(0u, 32768u, whole);
    out.start = start * draw.scale;
    out.mark = vec4f(mix(color.rgb, row.casing.rgb, 1.0), select(0.0, 1.0, !casing));
    return out;
}

@vertex
fn vs_line(@builtin(vertex_index) i: u32, @location(0) ab: vec4i, @location(1) row_flags: vec2u, @location(2) start: f32) -> LineOut {
    let p = vec4f(ab);
    return line(i, p.xy, p.zw, row_flags, start, false);
}

@vertex
fn vs_casing(@builtin(vertex_index) i: u32, @location(0) ab: vec4i, @location(1) row_flags: vec2u, @location(2) start: f32) -> LineOut {
    let p = vec4f(ab);
    return line(i, p.xy, p.zw, row_flags, start, true);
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

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    let len = in.size.x;
    let half = in.size.y;
    let d = capsule(in.at.xy, len);
    let gx = max(length(vec2f(dpdx(in.at.x), dpdy(in.at.x))), 1e-4);
    var alpha = clamp((half - d.x) / d.y + 0.5, 0.0, 1.0);
    if (in.flags & 1u) != 0u {
        alpha *= clamp(in.at.x / gx + 0.5, 0.0, 1.0);
    }
    if (in.flags & 2u) != 0u {
        alpha *= clamp((len - in.at.x) / gx + 0.5, 0.0, 1.0);
    }
    if in.size.z > 0.0 {
        let period = in.size.z + in.size.w;
        let s = in.start + clamp(in.at.x, 0.0, len);
        let m = s - floor(s / period) * period;
        alpha *= clamp((in.size.z / 2.0 - abs(m - in.size.z / 2.0)) / gx + 0.5, 0.0, 1.0);
    }
    // Pieces of a translucent line must not cover their joint twice.
    if (in.flags & 32768u) != 0u && (in.at.x < 0.0 || in.at.x >= len) {
        discard;
    }
    var rgb = in.color.rgb;
    // Chevrons on one-way streets.
    if (in.flags & 12u) != 0u && in.mark.a > 0.0 && half > 4.5 {
        let period = 140.0;
        var s = in.start + in.at.x;
        s = s - floor(s / period) * period - period / 2.0;
        s *= select(-1.0, 1.0, (in.flags & 4u) != 0u);
        let arm = min(half * 0.42, 4.0);
        let y = abs(in.at.y);
        let e = abs(s + y) * 0.7071;
        let ink = clamp((1.0 - e) / gx + 0.5, 0.0, 1.0) * clamp((arm - y) / gx + 0.5, 0.0, 1.0);
        rgb = mix(rgb, in.mark.rgb, ink * smoothstep(4.5, 6.0, half));
    }
    if alpha <= 0.0 || outside(in.tile, pixel, in.color.a) || in.at.w < 0.0 {
        discard;
    }
    return vec4f(haze(rgb, in.at.z), in.color.a * alpha);
}

// ------------------------------------------------------------- user lines --

struct StrokeOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec4f,
    // Position relative to both ends, for the joint planes.
    @location(1) rel: vec4f,
    @location(2) @interpolate(flat, either) color: vec4f,
    @location(3) @interpolate(flat, either) outline: vec4f,
    @location(4) @interpolate(flat, either) size: vec3f,
    @location(5) @interpolate(flat, either) cuts: vec4f,
}

@vertex
fn vs_stroke(@builtin(vertex_index) i: u32, @location(0) ab: vec4f, @location(1) cuts: vec4f, @location(2) color: vec4f, @location(3) outline: vec4f, @location(4) size: vec2f) -> StrokeOut {
    var out: StrokeOut;
    let a = draw.offset + ab.xy * draw.scale;
    let b = draw.offset + ab.zw * draw.scale;
    let len = max(distance(a, b), 1e-4);
    let dir = (b - a) / len;
    let c = corner(i);
    let px = max(place(mix(a, b, c.x), 0.0).clip.w / g.eye.w, 0.2) / g.misc.z;
    // User lines keep their width on the screen when the map is tilted.
    var k = max(px * g.misc.z, 1.0);
    if g.flat_map.w > 0.0 {
        k = max(1.0 + dot(mix(a, b, c.x), g.flat_map.xy), 1.0);
    }
    let half = max(size.x * k, px) / 2.0;
    let reach = half + size.y * k + px * 1.5;
    let along = mix(-reach, len + reach, c.x);
    let p = a + dir * along + vec2f(-dir.y, dir.x) * c.y * reach;
    let at = place(p, 0.0);
    out.clip = at.clip;
    out.at = vec4f(along, c.y * reach, at.clip.w, at.facing);
    if g.flat_map.w > 0.0 {
        out.at.z = 1.0 + dot(p, g.flat_map.xy);
    }
    out.rel = vec4f(p - a, p - b);
    out.color = color;
    out.outline = outline;
    out.size = vec3f(len, size.x, size.y);
    out.cuts = cuts;
    return out;
}

@fragment
fn fs_stroke(in: StrokeOut) -> @location(0) vec4f {
    let d = capsule(in.at.xy, in.size.x);
    let k = max(in.at.z / g.eye.w, 1.0);
    let half = in.size.y * k / 2.0;
    let full = half + in.size.z * k;
    let alpha = clamp((full - d.x) / d.y + 0.5, 0.0, 1.0);
    // Translucent lines must not cover a joint twice.
    let translucent = in.color.a < 0.999;
    let cut = translucent && (dot(in.rel.xy, in.cuts.xy) < 0.0 || (any(in.cuts.zw != vec2f(0.0)) && dot(in.rel.zw, in.cuts.zw) >= 0.0));
    if alpha <= 0.0 || cut || in.at.w < 0.0 {
        discard;
    }
    let inner = select(clamp((half - d.x) / d.y + 0.5, 0.0, 1.0), 1.0, in.size.z <= 0.0);
    let c = mix(in.outline, in.color, inner);
    return vec4f(haze(c.rgb, in.at.z), c.a * alpha);
}

// -------------------------------------------------------------- buildings --

struct MeshOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    @location(1) color: vec4f,
    @location(2) depth: f32,
}

fn mesh_color(height_row: vec2u, normal: vec4f) -> vec4f {
    let row = rows[min(height_row.y, ROWS - 1u)];
    let metres = f32(height_row.x) / 10.0;
    let grow = g.misc.w;
    // Light from the north-west, fixed to the ground.
    let light = normalize(vec2f(-0.45, -0.9));
    let sun = dot(normal.xy, light) * 0.5 + 0.5;
    let foot = mix(0.72, 1.0, normal.w);
    let wall = mix(g.wall.rgb, row.ink.rgb * 1.12, sun * sun * 0.95) * foot;
    let roof = row.ink.rgb * (1.0 + 0.22 * grow * smoothstep(8.0, 120.0, metres) * g.more.z);
    return vec4f(select(wall, roof, normal.z > 0.5), row.ink.a);
}

@vertex
fn vs_mesh(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f) -> MeshOut {
    let p = vec2f(pos);
    let color = mesh_color(height_row, normal);
    let metres = f32(height_row.x) / 10.0;
    let at = place(draw.offset + p * draw.scale, metres * g.more.x * g.misc.w);
    return MeshOut(select(NOWHERE, at.clip, color.a > 0.0), p, color, at.clip.w);
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    if outside(in.tile, pixel, in.color.a) {
        discard;
    }
    return vec4f(haze(in.color.rgb, in.depth), in.color.a);
}

// ----------------------------------------------------------------- relief --

const CELLS: f32 = 256.0;
const RIM: f32 = 2.0;

struct ShadeOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
}

@vertex
fn vs_shade(@location(0) pos: vec4i) -> ShadeOut {
    let p = vec2f(pos.xy);
    let at = place(draw.offset + p * draw.scale, 0.0);
    return ShadeOut(at.clip, draw.relief.xy + p * draw.relief.z, vec2f(at.clip.w, at.facing));
}

// Cubic B-spline from four bilinear samples (Sigg, Hadwiger, GPU Gems 2,
// chapter 20): large cells do not show as facets.
fn slope(uv: vec2f) -> vec2f {
    let size = CELLS + 2.0 * RIM;
    let x = uv * CELLS + RIM - 0.5;
    let i = floor(x);
    let t = x - i;
    let u = 1.0 - t;
    let w0 = u * u * u / 6.0;
    let w1 = (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0;
    let w3 = t * t * t / 6.0;
    let low = w0 + w1;
    let high = 1.0 - low;
    let a = (i - 0.5 + w1 / low) / size;
    let b = (i + 1.5 + w3 / high) / size;
    let top = textureSampleLevel(slopes, smooth_sampler, vec2f(a.x, a.y), 0.0).rg * low.x + textureSampleLevel(slopes, smooth_sampler, vec2f(b.x, a.y), 0.0).rg * high.x;
    let bottom = textureSampleLevel(slopes, smooth_sampler, vec2f(a.x, b.y), 0.0).rg * low.x + textureSampleLevel(slopes, smooth_sampler, vec2f(b.x, b.y), 0.0).rg * high.x;
    return top * low.y + bottom * high.y;
}

@fragment
fn fs_shade(in: ShadeOut) -> @location(0) vec4f {
    if in.depth.y < 0.0 {
        discard;
    }
    let s = slope(in.uv) * g.relief.z;
    let steep = length(s);
    let n = vec3f(-s, 1.0) / sqrt(1.0 + steep * steep);
    // Level ground keeps its colour; steep ground is a little darker anyway.
    let lit = (dot(n, g.light.xyz) - g.light.z) * 1.5 - (1.0 - n.z) * 0.3;
    // Below a slope of a few percent there is mostly noise of the model.
    let v = lit * smoothstep(0.015, 0.09, steep) * g.relief.w;
    let ink = select(g.gleam, g.shade, v < 0.0);
    var alpha = min(abs(v), 1.0) * ink.a;
    if g.flat_map.w <= 0.0 {
        alpha *= 1.0 - smoothstep(FAR * 0.55, FAR * 0.98, in.depth.x / g.eye.w) * (1.0 - g.globe.x);
    }
    return vec4f(ink.rgb, alpha);
}

// --------------------------------------------------------------- pictures --

struct PictureOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
    // Distances to the bounds of the layer, 1 = the width of the soft edge.
    @location(2) inside: vec4f,
}

@vertex
fn vs_picture(@location(0) pos: vec4i) -> PictureOut {
    // The grid may be cut at the bounds of the layer without a seam.
    let p = clamp(vec2f(pos.xy), draw.clip.xy, draw.clip.zw);
    let at = place(draw.offset + p * draw.scale, 0.0);
    return PictureOut(at.clip, draw.relief.xy + p * draw.relief.z, vec2f(at.clip.w, at.facing),
        vec4f(p - draw.bounds.xy, draw.bounds.zw - p) * draw.relief.w);
}

@fragment
fn fs_picture(in: PictureOut) -> @location(0) vec4f {
    // Colours are stored multiplied by their opacity.
    let c = textureSampleLevel(picture, smooth_sampler, in.uv, 0.0);
    if in.depth.y < 0.0 || c.a <= 0.0 {
        discard;
    }
    // The data ends here, the ground does not: no hard step between them.
    let near = min(min(in.inside.x, in.inside.y), min(in.inside.z, in.inside.w));
    return vec4f(haze(c.rgb / c.a, in.depth.x), c.a * draw.opacity * smoothstep(0.0, 1.0, near));
}

// Height above the sea at a place in the terrain tile.
fn ground(uv: vec2f) -> f32 {
    if draw.relief.w < 0.0 {
        return g.relief.x;
    }
    let x = clamp(uv, vec2f(0.0), vec2f(1.0)) * CELLS;
    let i = min(vec2i(x), vec2i(255));
    let t = x - vec2f(i);
    let a = textureLoad(heights, i, 0).r;
    let b = textureLoad(heights, i + vec2i(1, 0), 0).r;
    let c = textureLoad(heights, i + vec2i(0, 1), 0).r;
    let d = textureLoad(heights, i + vec2i(1, 1), 0).r;
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}

struct GroundOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) depth: f32,
}

@vertex
fn vs_ground(@location(0) pos: vec4i) -> GroundOut {
    let p = vec2f(pos.xy);
    let at = draw.offset + p * draw.scale;
    let h = (ground(draw.relief.xy + p * draw.relief.z) - g.relief.x) * g.relief.y;
    // Skirts hang down from the edges and close the cracks between tiles.
    let clip = g.matrix * vec4f(at, h - f32(pos.z) * abs(draw.relief.w), 1.0);
    return GroundOut(clip, at, clip.w);
}

@fragment
fn fs_ground(in: GroundOut) -> @location(0) vec4f {
    let ahead = vec2f(g.angles.z, -g.angles.w);
    let right = vec2f(g.angles.w, g.angles.z);
    let p = vec2f(dot(in.at, right), dot(in.at, ahead));
    let dx = dpdx(p);
    let dy = dpdy(p);
    let i = i32(p.y > g.splits.x) + i32(p.y > g.splits.y) + i32(p.y > g.splits.z);
    let s = g.slices[i];
    let uv = vec2f((p.x - s.x) * s.y, (s.z - p.y) * s.w);
    // Ground seen at a flat angle: four samples along the longer side of the
    // footprint of the pixel.
    let scale = vec2f(s.y, -s.w);
    let long = select(dy, dx, dot(dx, dx) > dot(dy, dy)) * scale / 4.0;
    var c = textureSampleLevel(flat_layers, smooth_sampler, uv - long * 1.5, i, 0.0).rgb;
    c += textureSampleLevel(flat_layers, smooth_sampler, uv - long * 0.5, i, 0.0).rgb;
    c += textureSampleLevel(flat_layers, smooth_sampler, uv + long * 0.5, i, 0.0).rgb;
    c += textureSampleLevel(flat_layers, smooth_sampler, uv + long * 1.5, i, 0.0).rgb;
    return vec4f(haze(c / 4.0, in.depth), 1.0);
}

@vertex
fn vs_raised(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i) -> MeshOut {
    let p = vec2f(pos);
    let color = mesh_color(height_row, normal);
    var floor_height = ground(draw.relief.xy + vec2f(foot) * draw.relief.z);
    if height_row.x == 0u {
        // Walls reach down to the ground on the lower side of a slope.
        floor_height = min(floor_height, ground(draw.relief.xy + p * draw.relief.z));
    }
    let h = (floor_height - g.relief.x) * g.relief.y + f32(height_row.x) / 10.0 * g.more.x * g.misc.w;
    let clip = g.matrix * vec4f(draw.offset + p * draw.scale, h, 1.0);
    return MeshOut(select(NOWHERE, clip, color.a > 0.0), p, color, clip.w);
}

// ----------------------------------------------------------------- labels --

struct QuadOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) rel: vec2f,
    @location(2) @interpolate(flat, either) half_size: vec2f,
    @location(3) @interpolate(flat, either) color: vec4f,
    @location(4) @interpolate(flat, either) edge: vec4f,
    @location(5) @interpolate(flat, either) shape: vec3f,
}

const ATLAS = vec2f(1024.0, 2048.0);

@vertex
fn vs_quad(@builtin(vertex_index) i: u32, @location(0) center_half: vec4f, @location(1) turn: vec2f, @location(2) uv: vec4u, @location(3) color: vec4f, @location(4) edge: vec4f, @location(5) shape: vec3f) -> QuadOut {
    let c = corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0);
    // Boxes get a border for antialiasing.
    let half = center_half.zw + shape.z;
    let r = c * half;
    let p = center_half.xy + vec2f(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x);
    var out: QuadOut;
    out.clip = vec4f(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    out.uv = (vec2f(uv.xy) + (c * 0.5 + 0.5) * vec2f(uv.zw)) / ATLAS;
    out.rel = r;
    out.half_size = center_half.zw;
    out.color = color;
    out.edge = edge;
    out.shape = shape;
    return out;
}

@fragment
fn fs_quad(in: QuadOut) -> @location(0) vec4f {
    let value = textureSampleLevel(atlas, smooth_sampler, in.uv, 0.0).r;
    if in.shape.z > 1.5 {
        let far = length(in.rel);
        let thick = in.shape.y * 0.5;
        var d = abs(far - in.half_size.x + thick) - thick;
        if in.shape.x < 3.1415927 {
            // From the straight cut at the end of the arc.
            let past = atan2(abs(in.rel.x), -in.rel.y) - in.shape.x;
            d = max(d, far * sin(clamp(past, -1.5707963, 1.5707963)));
        }
        return vec4f(in.color.rgb, in.color.a * clamp(0.5 - d * g.misc.z, 0.0, 1.0));
    }
    if in.shape.z > 0.5 {
        let q = abs(in.rel) - in.half_size + in.shape.x;
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - in.shape.x;
        let alpha = clamp(0.5 - d * g.misc.z, 0.0, 1.0);
        let inner = clamp(0.5 - (d + in.shape.y) * g.misc.z, 0.0, 1.0);
        let c = mix(in.edge, in.color, inner);
        return vec4f(c.rgb, c.a * alpha);
    }
    // Signed distance to the outline in device pixels, positive inside.
    let d = (value - 0.5) * in.shape.x * g.misc.z;
    if in.shape.y > 0.0 {
        let w = in.shape.y * g.misc.z;
        return vec4f(in.color.rgb, in.color.a * smoothstep(-w - 0.7, -w * 0.45, d));
    }
    return vec4f(in.color.rgb, in.color.a * clamp(d + 0.5, 0.0, 1.0));
}
