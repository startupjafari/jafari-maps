// ----------------------------------------------------------------- relief --

@group(1) @binding(0) var slopes: texture_2d<f32>;
@group(1) @binding(1) var heights: texture_2d<f32>;
@group(2) @binding(0) var flat_layers: texture_2d_array<f32>;

const CELLS: f32 = 256.0;
const RIM: f32 = 2.0;

struct ShadeOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
    @location(2) at: vec2f,
    // Of the light on a sphere: along the slopes to the east and to the south.
    @location(3) along: vec2f,
}

@vertex
fn vs_shade(@location(0) pos: vec4i) -> ShadeOut {
    let p = vec2f(pos.xy);
    let on = draw.offset + p * draw.scale;
    let at = place(on, 0.0);
    // The light comes from the same side of the screen everywhere, and the axes of the ground are turned to it: they
    // are other ones in every frame, the picture must not be.
    var along = g.light.xy;
    if g.more.w > 0.0 && g.globe.x > 0.0 {
        let t = turned(on);
        along = mix(along, vec2f(dot(t.east, g.light.xyz), dot(t.south, g.light.xyz)), g.globe.x);
    }
    return ShadeOut(at.clip, draw.relief.xy + p * draw.relief.z, vec2f(at.clip.w, at.facing), on, along);
}

// Not a part of the ground that this pass shows.
fn unseen(in: ShadeOut) -> bool {
    return in.depth.y < 0.0 || (g.more.w > 1.5 && !beyond(in.at));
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
    if unseen(in) {
        discard;
    }
    let s = slope(in.uv) * g.relief.z;
    let steep = length(s);
    let n = vec3f(-s, 1.0) / sqrt(1.0 + steep * steep);
    // Level ground keeps its colour; steep ground is a little darker anyway.
    let along = select(g.light.xy, in.along, g.more.w > 0.0);
    let lit = (dot(n, vec3f(along, g.light.z)) - g.light.z) * 1.5 - (1.0 - n.z) * 0.3;
    // Below a slope of a few percent there is mostly noise of the model.
    // Under it the colours of slopes would no longer be those of the legend.
    let quiet = 1.0 - 0.55 * g.light.w;
    let v = lit * smoothstep(0.015, 0.09, steep) * g.relief.w * quiet;
    let ink = select(g.gleam, g.shade, v < 0.0);
    var alpha = min(abs(v), 1.0) * ink.a;
    if g.flat_map.w <= 0.0 {
        alpha *= 1.0 - smoothstep(FAR * 0.55, FAR * 0.98, in.depth.x / g.eye.w) * (1.0 - g.globe.x);
    }
    return vec4f(ink.rgb, alpha);
}

// Classes of steepness: where they begin, degrees, and their colours for the dark theme, then for the light one. The SDK
// has the same table for legends (src/slopes.ts), a test compares them.
const STEEP = array<f32, 5>(5.0, 15.0, 25.0, 35.0, 45.0);
const STEEP_INK = array<vec3f, 10>(
    vec3f(92.0, 74.0, 22.0), vec3f(150.0, 98.0, 24.0), vec3f(212.0, 112.0, 44.0), vec3f(244.0, 138.0, 112.0), vec3f(255.0, 204.0, 214.0),
    vec3f(247.0, 224.0, 139.0), vec3f(240.0, 168.0, 60.0), vec3f(220.0, 95.0, 46.0), vec3f(168.0, 38.0, 63.0), vec3f(84.0, 16.0, 76.0));
const STEEP_SHARE: f32 = 0.7;

@fragment
fn fs_slopes(in: ShadeOut) -> @location(0) vec4f {
    // True slopes, whatever the light and the raised surface make of them.
    let angle = degrees(atan(length(slope(in.uv))));
    let pixel = clamp(fwidth(angle), 1e-3, 5.0);
    if unseen(in) || angle < STEEP[0] - pixel {
        discard;
    }
    let first = select(5, 0, g.more.z > 0.5);
    var ink = STEEP_INK[first];
    for (var i = 1; i < 5; i++) {
        ink = mix(ink, STEEP_INK[first + i], clamp((angle - STEEP[i]) / pixel + 0.5, 0.0, 1.0));
    }
    var alpha = clamp((angle - STEEP[0]) / pixel + 0.5, 0.0, 1.0) * STEEP_SHARE * g.light.w;
    if g.flat_map.w <= 0.0 {
        alpha *= 1.0 - smoothstep(FAR * 0.55, FAR * 0.98, in.depth.x / g.eye.w) * (1.0 - g.globe.x);
    }
    return vec4f(ink / 255.0, alpha);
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
    let up = h - f32(pos.z) * abs(draw.relief.w);
    if g.globe.x > 0.0 {
        // The pictures of the ground are taken from above, see `Slice`.
        let clip = place(at, up).clip;
        return GroundOut(clip, turned(at).at.xy * g.globe.y, clip.w);
    }
    let clip = g.matrix * vec4f(at, up, 1.0);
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
