// ---------------------------------------------------------------- shadows --
// The map of shadows looks at the ground from above: a texel is the place where a ray of the Sun meets the plane of the centre,
// its depth is the height the ray comes from. So texels are as large on the ground under a low Sun as under a high one, and walls
// need no bias that grows with the slope.

struct Shade {
    // How far a shadow goes per height, to the east and to the south; depth = z * height + w.
    slant: vec4f,
    // Corner of the detailed square, 1 / side, pixels of a texel. Then those of the wide one.
    near: vec4f,
    wide: vec4f,
    // Direction to the Sun, strength of its light.
    light: vec4f,
    // What lies in the shadow turns to this colour, by this share.
    ink: vec4f,
    // Taps across the filter, 1 / texels of a square, height that does not count, pixels.
    look: vec4f,
}

@group(2) @binding(1) var<uniform> shade: Shade;
@group(2) @binding(2) var shadow_map: texture_depth_2d;
@group(2) @binding(3) var shadow_sampler: sampler_comparison;

fn on_plane(at: vec3f) -> vec2f {
    return at.xy - at.z * shade.slant.xy;
}

// ------------------------------------------------------------- the map of them

fn thrown(p: vec2f, height: f32, height_row: vec2u, normal: vec4f) -> vec4f {
    let at = vec3f(draw.offset + p * draw.scale, height);
    let uv = (on_plane(at) - shade.near.xy) * shade.near.z;
    let shown = rows[min(height_row.y, ROWS - 1u)].ink.a > 0.0;
    // The outline of a building that is drawn by its parts lies on the ground.
    let flat_roof = height_row.x == 0u && normal.z > 0.5;
    return select(NOWHERE, vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, at.z * shade.slant.z + shade.slant.w, 1.0), shown && !flat_roof);
}

@vertex
fn vs_cast(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f) -> @builtin(position) vec4f {
    return thrown(vec2f(pos), mesh_height(height_row), height_row, normal);
}

@vertex
fn vs_cast_raised(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i) -> @builtin(position) vec4f {
    return thrown(vec2f(pos), raised_height(vec2f(pos), height_row, vec2f(foot)), height_row, normal);
}

// ------------------------------------------------------------------ its answer

fn tap(uv: vec2f, second: f32, depth: f32) -> f32 {
    let q = clamp(uv, vec2f(shade.look.y), vec2f(1.0 - shade.look.y));
    return textureSampleCompareLevel(shadow_map, shadow_sampler, vec2f((q.x + second) * 0.5, q.y), depth);
}

// Share of the light at a place of one square; `second`: which one, 0 or 1.
fn filtered(uv: vec2f, second: f32, height: f32) -> f32 {
    let n = i32(shade.look.x);
    let texel = shade.look.y;
    let first = 0.5 - shade.look.x * 0.5;
    let depth = (height + shade.look.z) * shade.slant.z + shade.slant.w;
    var sum = 0.0;
    if n > 2 {
        // Most places are all light or all dark, which the corners tell.
        for (var i = 0; i < 4; i++) {
            sum += tap(uv + (vec2f(f32(i & 1), f32(i >> 1u)) * (shade.look.x - 1.0) + first) * texel, second, depth);
        }
        if sum <= 0.0 || sum >= 4.0 {
            return sum / 4.0;
        }
        sum = 0.0;
    }
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            sum += tap(uv + (vec2f(f32(x), f32(y)) + first) * texel, second, depth);
        }
    }
    return sum / (shade.look.x * shade.look.x);
}

fn inside(uv: vec2f) -> f32 {
    let e = min(uv, 1.0 - uv);
    return clamp(min(e.x, e.y) * 16.0, 0.0, 1.0);
}

// Share of the sunlight that comes to a place. A wall is asked a little in front of itself, or it would lie in its own shadow.
fn sunlit(at: vec3f, normal: vec2f) -> f32 {
    if shade.light.w <= 0.0 {
        return 1.0;
    }
    let reach = shade.look.x * 0.5 + 1.0;
    let p = on_plane(at);
    let a = (p + normal * shade.near.w * reach - shade.near.xy) * shade.near.z;
    let b = (p + normal * shade.wide.w * reach - shade.wide.xy) * shade.wide.z;
    let close = inside(a);
    var light = 0.0;
    if close > 0.0 {
        light = filtered(a, 0.0, at.z) * close;
    }
    if close < 1.0 {
        // Beyond both squares nothing is known: it is light there.
        light += mix(1.0, filtered(b, 1.0, at.z), inside(b)) * (1.0 - close);
    }
    return light;
}

// ------------------------------------------------------------------ the ground

fn ground_ink(at: vec3f, w: f32) -> vec4f {
    var alpha = (1.0 - sunlit(at, vec2f(0.0))) * shade.ink.a;
    if g.flat_map.w <= 0.0 {
        alpha *= 1.0 - smoothstep(FAR * 0.55, FAR * 0.98, w / g.eye.w);
    }
    return vec4f(shade.ink.rgb, alpha);
}

struct ShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec4f,
}

// Both squares on the plane.
@vertex
fn vs_shadow(@builtin(vertex_index) i: u32) -> ShadowOut {
    let q = corner(i);
    let low = min(shade.near.xy, shade.wide.xy);
    let high = max(shade.near.xy + 1.0 / shade.near.z, shade.wide.xy + 1.0 / shade.wide.z);
    let p = mix(low, high, vec2f(q.x, q.y * 0.5 + 0.5));
    let clip = g.matrix * vec4f(p, 0.0, 1.0);
    return ShadowOut(clip, vec4f(p, 0.0, clip.w));
}

// The raised ground from above, in the pictures that cover it.
@vertex
fn vs_draped(@location(0) pos: vec4i) -> ShadowOut {
    let p = vec2f(pos.xy);
    let at = draw.offset + p * draw.scale;
    let h = (ground(draw.relief.xy + p * draw.relief.z) - g.relief.x) * g.relief.y;
    return ShadowOut(g.matrix * vec4f(at, 0.0, 1.0), vec4f(at, h, 1.0));
}

@fragment
fn fs_shadow(in: ShadowOut) -> @location(0) vec4f {
    return ground_ink(in.at.xyz, in.at.w);
}

// ------------------------------------------------------------------- buildings

struct LitOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    @location(1) color: vec4f,
    // Of the same place in the shadow.
    @location(2) dark: vec3f,
    @location(3) at: vec4f,
    @location(4) @interpolate(flat, either) side: vec2f,
}

fn lit_out(p: vec2f, height: f32, height_row: vec2u, normal: vec4f, paint: vec4f) -> LitOut {
    let row = rows[min(height_row.y, ROWS - 1u)];
    let ink = mix(row.ink.rgb, paint.rgb, paint.a);
    let wall = wall_ink(paint);
    let foot = mix(0.78, 1.0, normal.w);
    let roof = normal.z > 0.5;
    // Without direct light: the roof under the whole sky, walls under a half of it.
    let even = select(mix(wall, ink, 0.4) * foot, ink, roof);
    let facing = max(dot(normal.xy, shade.light.xy), 0.0);
    // The roof keeps its colour in the light: from above it is the colour of the map.
    let bright = select(mix(wall * 0.88, ink * 1.16, sqrt(facing)) * foot, ink * (1.0 + 0.06 * g.misc.w), roof);
    let dark = select(wall * 0.88 * foot, mix(ink, shade.ink.rgb, shade.ink.a * 0.8 * g.misc.w), roof);
    let at = vec3f(draw.offset + p * draw.scale, height);
    let clip = g.matrix * vec4f(at, 1.0);
    let s = shade.light.w;
    return LitOut(select(NOWHERE, clip, row.ink.a > 0.0), p, vec4f(mix(even, bright, s), row.ink.a), mix(even, dark, s), vec4f(at, clip.w), select(normal.xy, vec2f(0.0), roof));
}

@vertex
fn vs_lit(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f) -> LitOut {
    return lit_out(vec2f(pos), mesh_height(height_row), height_row, normal, vec4f(0.0));
}

@vertex
fn vs_lit_painted(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(4) paint: vec4f) -> LitOut {
    return lit_out(vec2f(pos), mesh_height(height_row), height_row, normal, paint);
}

@vertex
fn vs_lit_raised(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i) -> LitOut {
    return lit_out(vec2f(pos), raised_height(vec2f(pos), height_row, vec2f(foot)), height_row, normal, vec4f(0.0));
}

@vertex
fn vs_lit_raised_painted(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i, @location(4) paint: vec4f) -> LitOut {
    return lit_out(vec2f(pos), raised_height(vec2f(pos), height_row, vec2f(foot)), height_row, normal, paint);
}

@fragment
fn fs_lit(in: LitOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    if outside(in.tile, pixel, in.color.a) {
        discard;
    }
    // A wall turned away from the Sun has no light to lose.
    var light = 1.0;
    if any(in.color.rgb != in.dark) {
        light = sunlit(in.at.xyz, in.side);
    }
    return vec4f(haze(mix(in.dark, in.color.rgb, light), in.at.w), in.color.a);
}
