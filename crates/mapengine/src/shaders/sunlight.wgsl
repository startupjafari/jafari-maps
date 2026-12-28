// -------------------------------------------------------- light without air --
// The day, the night and the shadows of mountains on a body without air. The light goes into the opacity of the picture first,
// where pieces that overlap replace each other, and is then taken from the colours at once: no seams.
//
// Shadows are found in a net around the axis to the Sun, see shade.rs: x is the angle from the subsolar point, y the way around
// it, so every ray of the Sun runs along a row. A pass finds the highest ray that the ground within so many texels holds back,
// the next one twice as many: ten passes look a thousand texels far.

struct Night {
    // Angles from the corner of the net to the centre of the map, 1 / size of the whole texture in these angles.
    net: vec4f,
    // Used part of the texture; 1 when the net goes all the way around; 1 when there is a net, 2 when its texels are larger
    // than pixels.
    span: vec4f,
    // Angle of the first texel and of a step, radius of the body in metres, side of the texture in texels.
    bake: vec4f,
    // Of the wide net: the texel towards the Sun from the near one, its angle, the row of the first row of the near one, rows
    // for each of its rows (0: there is no wide net).
    wide: vec4f,
}

@group(2) @binding(0) var<uniform> night: Night;
@group(2) @binding(1) var field: texture_2d<f32>;
@group(2) @binding(2) var other_field: texture_2d<f32>;

// Half of the width of the Sun, radians.
const SUN_HALF: f32 = 0.00465;
// What is left where the Sun does not shine: enough to find the way over the map. No part of the picture is really that light.
const LEFT: f32 = 0.012;

// Angles to a place from the centre of the map: away from the Sun and around its axis. `at` as in `Turned`.
fn from_centre(at: vec3f) -> vec2f {
    let c0 = g.sun.z;
    let s0 = max(length(g.sun.xy), 1e-6);
    let d = dot(at, g.sun.xyz);
    let c1 = c0 + d;
    let s1 = sqrt(max(1.0 - c1 * c1, 0.0));
    let ds = -d * (c0 + c1) / (s1 + s0);
    let first = vec3f(-c0 * g.sun.xy, s0 * s0) / s0;
    let second = cross(first, g.sun.xyz);
    return vec2f(atan2(ds * c0 - d * s0, c1 * c0 + s1 * s0), atan2(dot(at, second), s0 + dot(at, first)));
}

fn open_at(uv: vec2f, texel: vec2f) -> f32 {
    var p = uv;
    if night.span.z > 0.0 {
        p.y = fract(p.y / night.span.y) * night.span.y;
    }
    return textureSampleLevel(field, smooth_sampler, clamp(p, texel * 0.5, night.span.xy - texel * 0.5), 0.0).r;
}

// A cubic B-spline of sixteen texels in four samples: between two rows of the net the edge of a shadow would be a flight of steps.
fn smoothed(uv: vec2f, texel: vec2f) -> f32 {
    let x = uv / texel - 0.5;
    let i = floor(x);
    let f = x - i;
    let g0 = 1.0 - f;
    let w0 = g0 * g0 * g0 / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let low = w0 + w1;
    let a = (i - 0.5 + w1 / low) * texel;
    let b = (i + 1.5 + w3 / (w2 + w3)) * texel;
    let top = mix(open_at(b, texel), open_at(vec2f(a.x, b.y), texel), low.x);
    let bottom = mix(open_at(vec2f(b.x, a.y), texel), open_at(a, texel), low.x);
    return mix(top, bottom, low.y);
}

fn lit_level(high: f32) -> f32 {
    return smoothstep(-SUN_HALF, SUN_HALF, high);
}

// Share of the Sun that is seen from the ground there, `angles` as in `from_centre`. `high` is the sine of its height over a level horizon.
fn shines(angles: vec2f, high: f32) -> f32 {
    let level = lit_level(high);
    if night.span.w <= 0.0 {
        return level;
    }
    let uv = (angles + night.net.xy) * night.net.zw;
    let texel = 1.0 / vec2f(textureDimensions(field));
    var v = uv.y;
    if night.span.z > 0.0 {
        v = fract(v / night.span.y) * night.span.y;
    }
    let inside = min(vec2f(uv.x, v), night.span.xy - vec2f(uv.x, v)) / texel;
    let sure = clamp(min(inside.x, select(inside.y, 1.0, night.span.z > 0.0)), 0.0, 1.0);
    // Texels smaller than pixels have no steps to smooth.
    var found = 0.0;
    if night.span.w > 1.5 {
        found = smoothed(uv, texel);
    } else {
        found = open_at(uv, texel);
    }
    return mix(level, found, sure);
}

// Of the light that comes from straight above. The law of Lommel and Seeliger, seen from above: dust does not darken towards
// the terminator as paper does.
fn sunlit(share: f32, high: f32, slope_there: vec2f, along: vec2f) -> f32 {
    let on = max(dot(vec3f(-slope_there, 1.0), vec3f(along, high)), 0.0) / sqrt(1.0 + dot(slope_there, slope_there));
    let light = share * 2.0 * on / (1.0 + on);
    return pow(LEFT + (1.0 - LEFT) * light, 1.0 / 2.2);
}

struct LitOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) facing: f32,
    @location(2) at: vec2f,
    @location(3) turned: vec3f,
    @location(4) along: vec2f,
    @location(5) angles: vec2f,
}

// Over a tile of the heights.
@vertex
fn vs_lit(@location(0) pos: vec4i) -> LitOut {
    let p = clamp(vec2f(pos.xy), draw.clip.xy, draw.clip.zw);
    let on = draw.offset + p * draw.scale;
    let seen = place(on, 0.0);
    let t = turned(on);
    return LitOut(seen.clip, draw.relief.xy + p * draw.relief.z, seen.facing, on, t.at,
        vec2f(dot(t.east, g.sun.xyz), dot(t.south, g.sun.xyz)), from_centre(t.at));
}

@fragment
fn fs_lit(in: LitOut) -> @location(0) vec4f {
    if in.facing < 0.0 || (g.more.w > 1.5 && !beyond(in.at)) {
        discard;
    }
    // Where the net goes all the way around the angle jumps somewhere: not between two corners of a cell.
    var angles = in.angles;
    if night.span.z > 0.0 {
        angles = from_centre(in.turned);
    }
    let high = dot(vec3f(in.turned.xy, 1.0 + in.turned.z), g.sun.xyz);
    return vec4f(0.0, 0.0, 0.0, sunlit(shines(angles, high), high, slope(in.uv), in.along));
}

fn level_light(at: vec3f) -> f32 {
    let high = dot(vec3f(at.xy, 1.0 + at.z), g.sun.xyz);
    return sunlit(lit_level(high), high, vec2f(0.0), vec2f(0.0));
}

struct ScreenOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) i: u32) -> ScreenOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return ScreenOut(vec4f(p * 2.0 - 1.0, 0.5, 1.0), vec2f(p.x, 1.0 - p.y));
}

// Over everything first: where there are no heights, and between the tiles. Without heights there are no shadows either.
@fragment
fn fs_globe(in: ScreenOut) -> @location(0) vec4f {
    let r = g.globe.y;
    var at = vec3f(0.0);
    var there = 1.0;
    if g.flat_map.w > 0.0 {
        // The rectangle of the ground that this slice shows, see `Slice`.
        let s = g.slices[0];
        let right = s.x + in.at.x / s.y;
        let ahead = s.z - in.at.y / s.w;
        let p = vec2f(right * g.angles.w + ahead * g.angles.z, right * g.angles.z - ahead * g.angles.w);
        if g.globe.x > 0.0 {
            let q = p / r;
            let k = dot(q, q);
            there = step(k, 1.0);
            at = vec3f(q, -k / (1.0 + sqrt(max(1.0 - k, 0.0))));
        } else {
            at = turned(p).at;
        }
    } else {
        let ray = sight(in.at * g.screen.xy);
        if g.globe.x > 0.5 {
            let a = dot(ray, ray);
            let b = dot(g.eye.xyz, ray) + r * ray.z;
            let c = dot(g.eye.xyz, g.eye.xyz) + 2.0 * g.eye.z * r;
            let disc = b * b - a * c;
            let near = sqrt(max(r * r - disc / a, 0.0));
            // Whole on every pixel that has some of the ground: that is already mixed with the black sky.
            there = step(near, r + 0.5 * max(fwidth(near), 1e-3)) * step(b, 0.0);
            at = (g.eye.xyz + ray * ((-b - sqrt(max(disc, 0.0))) / a)) / r;
        } else {
            there = step(ray.z, -1e-3);
            at = turned(g.eye.xy - ray.xy * g.eye.z / min(ray.z, -1e-3)).at;
        }
    }
    return vec4f(0.0, 0.0, 0.0, mix(1.0, level_light(at), there));
}

// The colours are multiplied by the opacity, which becomes whole again.
@fragment
fn fs_whole(in: ScreenOut) -> @location(0) vec4f {
    return vec4f(0.0, 0.0, 0.0, 1.0);
}

// ------------------------------------------------------------- the net of them

// Metres in three bytes: a step is 2.4 mm. Textures of floats cannot be drawn into everywhere.
const DEEP: f32 = 20000.0;

fn pack(metres: f32) -> vec3f {
    let v = u32(clamp((metres + DEEP) / (2.0 * DEEP), 0.0, 1.0) * 16777215.0);
    return vec3f(f32(v >> 16u), f32((v >> 8u) & 255u), f32(v & 255u)) / 255.0;
}

fn unpack(c: vec4f) -> f32 {
    let b = round(c.rgb * 255.0);
    return ((b.r * 65536.0 + b.g * 256.0 + b.b) / 16777215.0) * 2.0 * DEEP - DEEP;
}

// How many texels away the mountain stands, in the fourth byte.
fn far_in(steps: f32) -> f32 {
    return log2(steps + 1.0) / 12.0;
}

fn far_out(byte: f32) -> f32 {
    return exp2(byte * 12.0) - 1.0;
}

struct HighOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    // Before the angle is taken: it jumps somewhere, this does not.
    @location(1) around: vec2f,
    @location(2) @interpolate(flat, either) known: f32,
}

// Heights of a tile into the net. `to`: corner and scale as in `Draw`, the way around to its middle, a turn more for the second
// copy; `window` as `Draw.relief`.
@vertex
fn vs_high(@location(0) pos: vec4i, @location(1) to: vec4f, @location(2) window: vec4f, @location(3) more: f32) -> HighOut {
    let p = vec2f(pos.xy);
    let at = turned(to.xy + p * to.z).at;
    let a = from_centre(at);
    let round = a.y - to.w;
    let around = to.w + round - TAU * floor(round / TAU + 0.5) + more;
    let uv = (vec2f(a.x, around) + night.net.xy) * night.net.zw;
    let s0 = max(length(g.sun.xy), 1e-6);
    let first = vec3f(-g.sun.z * g.sun.xy, s0 * s0) / s0;
    let second = cross(first, g.sun.xyz);
    return HighOut(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.5, 1.0), window.xy + p * window.z,
        vec2f(s0 + dot(at, first), dot(at, second)), window.w);
}

@fragment
fn fs_high(in: HighOut) -> @location(0) vec4f {
    let row = in.clip.y / night.bake.w / night.net.w - night.net.y;
    let off = atan2(in.around.y, in.around.x) - row;
    // A triangle over the place where the angle jumps, or over the axis.
    if in.known <= 0.0 || abs(off - TAU * floor(off / TAU + 0.5)) > 0.1 {
        discard;
    }
    let x = clamp(in.uv, vec2f(0.0), vec2f(1.0)) * CELLS;
    let i = min(vec2i(x), vec2i(255));
    let t = x - vec2f(i);
    let top = mix(textureLoad(heights, i, 0).r, textureLoad(heights, i + vec2i(1, 0), 0).r, t.x);
    let low = mix(textureLoad(heights, i + vec2i(0, 1), 0).r, textureLoad(heights, i + vec2i(1, 1), 0).r, t.x);
    return vec4f(pack(mix(top, low, t.y)), 0.0);
}

struct PassOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat, either) number: i32,
}

// One triangle for every pass: WebGL 2 has no first instance.
@vertex
fn vs_pass(@builtin(vertex_index) n: u32) -> PassOut {
    let i = n % 3u;
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return PassOut(vec4f(p * 2.0 - 1.0, 0.5, 1.0), i32(n / 3u));
}

// Height over a place of a ray that comes from `way` radians nearer to the Sun, where it is `high`: the distance from the axis
// stays the same. `far` is the angle from the subsolar point to that place.
fn along_ray(high: f32, far: f32, way: f32) -> f32 {
    let less = -2.0 * sin(PI * 0.5 - far + way * 0.5) * sin(way * 0.5) / sin(far);
    return high + (high + night.bake.z) * less;
}

fn texel_angle(x: i32) -> f32 {
    return night.bake.x + (f32(x) + 0.5) * night.bake.y;
}

// 0: from the heights to the first texel; n: 2^(n-1) texels on from the pass before.
@fragment
fn fs_pass(in: PassOut) -> @location(0) vec4f {
    let p = vec2i(in.clip.xy);
    let steps = 1 << u32(max(in.number - 1, 0));
    let here = select(textureLoad(field, p, 0), vec4f(0.0), in.number == 0);
    if p.x < steps {
        return here;
    }
    let behind = textureLoad(field, vec2i(p.x - steps, p.y), 0);
    if all(behind.rgb == vec3f(0.0)) {
        return here;
    }
    let ray = along_ray(unpack(behind), texel_angle(p.x), f32(steps) * night.bake.y);
    if ray <= unpack(here) {
        return here;
    }
    let way = f32(steps) + select(far_out(behind.a), 0.0, in.number == 0);
    return vec4f(pack(ray), far_in(way));
}

// Of the wide net: the ground itself holds rays back as well.
@fragment
fn fs_top(in: PassOut) -> @location(0) vec4f {
    let p = vec2i(in.clip.xy);
    let ray = textureLoad(field, p, 0);
    let ground = textureLoad(other_field, p, 0);
    return select(vec4f(ground.rgb, 0.0), ray, unpack(ray) > unpack(ground));
}

fn penumbra(ground_there: f32, ray: f32, way: f32) -> f32 {
    // Radians to metres; at least a twentieth of a texel in height, or the steps of the net would show.
    let half = night.bake.z * (way * SUN_HALF + night.bake.y * 0.05);
    return smoothstep(-half, half, ground_there - ray);
}

// Share of the Sun over every texel.
@fragment
fn fs_open(in: PassOut) -> @location(0) vec4f {
    let p = vec2i(in.clip.xy);
    let rays = textureLoad(field, p, 0);
    let ground_there = unpack(textureLoad(other_field, p, 0));
    let own = penumbra(ground_there, unpack(rays), far_out(rays.a) * night.bake.y);
    return vec4f(select(own, 1.0, all(rays.rgb == vec3f(0.0))), 0.0, 0.0, 1.0);
}

// The same under the shadows from the wide net, multiplied with what is there.
@fragment
fn fs_beyond(in: PassOut) -> @location(0) vec4f {
    let p = vec2i(in.clip.xy);
    let size = vec2i(textureDimensions(field));
    let y = night.wide.z + (f32(p.y) + 0.5) * night.wide.w - 0.5;
    let row = i32(floor(y));
    let x = i32(night.wide.x);
    let a = textureLoad(field, vec2i(x, clamp(row, 0, size.y - 1)), 0);
    let b = textureLoad(field, vec2i(x, clamp(row + 1, 0, size.y - 1)), 0);
    let high = mix(unpack(a), unpack(b), y - floor(y));
    let far = texel_angle(p.x);
    let way = far - night.wide.y;
    let ground_there = unpack(textureLoad(other_field, p, 0));
    return vec4f(penumbra(ground_there, along_ray(high, far, way), way), 0.0, 0.0, 1.0);
}
