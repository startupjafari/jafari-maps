// The sky around the globe and the light of the Sun on the map.

struct Sky {
    // Cosine and sine of the right ascension over the centre of the map.
    turn: vec4f,
    // Haze, stars, samples along a ray.
    show: vec4f,
    // From the axes of the sky to those of the map on another body; the fourth number of the first one is 1 when they are
    // there.
    axes: array<vec4f, 3>,
}

@group(2) @binding(0) var<uniform> sky: Sky;
// How much light comes from outside: x cosine to the Sun, y height; colours, then all colours past the dust. See sky.rs.
@group(2) @binding(1) var arrives: texture_2d<f32>;

// Units: the radius of the Earth. The air is some three times as high as the real one, which would be a line of three pixels;
// the light it takes away straight down is the real one. The same numbers as in sky.rs.
const TOP: f32 = 0.028;
const AIR: f32 = 0.0035;
const DUST: f32 = 0.0009;
const AIR_DEPTH = vec3f(0.0464, 0.1085, 0.2648);
const DUST_DEPTH: f32 = 0.012;
const LOWEST: f32 = -0.3;
const SUN: f32 = 14.0;
const SPACE = vec3f(0.012, 0.016, 0.031);

struct SkyOut {
    @builtin(position) clip: vec4f,
    @location(0) screen: vec2f,
}

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return SkyOut(vec4f(p * 2.0 - 1.0, 0.5, 1.0), vec2f(p.x, 1.0 - p.y) * g.screen.xy);
}

struct Air {
    // Light that the air sends to the eye.
    light: vec3f,
    // Share of the light behind it that comes through.
    clear: vec3f,
}

// Single scattering between two places of a ray.
fn air(o: vec3f, ray: vec3f, near: f32, far: f32) -> Air {
    let even = g.sun_globe.w <= 0.0;
    let steps = i32(sky.show.z);
    let part = (far - near) / sky.show.z;
    var depth = vec2f(0.0);
    var by_air = vec3f(0.0);
    var by_dust = vec3f(0.0);
    for (var i = 0; i < steps; i++) {
        let p = o + ray * (near + (f32(i) + 0.5) * part);
        let far_out = length(p);
        let h = max(far_out - 1.0, 0.0);
        let here = exp(-h / vec2f(AIR, DUST)) / vec2f(AIR, DUST) * part;
        // Half of this step lies before its middle.
        let mid = depth + here * 0.5;
        depth += here;
        let high = select(dot(p, g.sun.xyz) / far_out, 1.0, even);
        let sunlit = textureSampleLevel(arrives, smooth_sampler, vec2f((high - LOWEST) / (1.0 - LOWEST), h / TOP), 0.0);
        let through = exp(-(AIR_DEPTH * mid.x + DUST_DEPTH * 1.1 * mid.y)) * sunlit.rgb * sunlit.a;
        by_air += here.x * through;
        by_dust += here.y * through;
    }
    let c = select(dot(ray, g.sun.xyz), 0.0, even);
    let rayleigh = 3.0 / (16.0 * PI) * (1.0 + c * c);
    let k = 0.76;
    let mie = 3.0 / (8.0 * PI) * (1.0 - k * k) * (1.0 + c * c) / ((2.0 + k * k) * pow(1.0 + k * k - 2.0 * k * c, 1.5));
    let light = SUN * (by_air * AIR_DEPTH * rayleigh + by_dust * DUST_DEPTH * mie);
    return Air(light, exp(-(AIR_DEPTH * depth.x + DUST_DEPTH * 1.1 * depth.y)));
}

// The screen shows colours as they are stored.
fn shown(light: vec3f) -> vec3f {
    return pow(1.0 - exp(-light), vec3f(1.0 / 2.2));
}

struct Look {
    o: vec3f,
    ray: vec3f,
    // Along the ray to the place nearest to the centre of the Earth, and how far that is from it.
    middle: f32,
    near: f32,
    // Part of the pixel on the globe.
    on_globe: f32,
}

fn look(screen: vec2f) -> Look {
    let ray = normalize(sight(screen));
    let o = (g.eye.xyz + vec3f(0.0, 0.0, g.globe.y)) / g.globe.y;
    let b = -dot(o, ray);
    let near = length(o + ray * b);
    let edge = max(fwidth(near), 1e-7);
    return Look(o, ray, b, near, clamp((1.0 - near) / edge + 0.5, 0.0, 1.0));
}

// Space, the Sun and the air beside the globe.
@fragment
fn fs_space(in: SkyOut) -> @location(0) vec4f {
    let l = look(in.screen);
    var color = SPACE;
    let off = length(l.ray - g.sun.xyz);
    if g.more.w > 0.0 {
        // Nothing around the Sun shines without air.
        color = vec3f(1.0, 0.98, 0.94) * (1.0 - smoothstep(0.0042, 0.0056, off)) * step(1e-6, g.sun_globe.w);
    } else if g.sun_globe.w > 0.0 {
        color += vec3f(1.0, 0.98, 0.94) * (1.0 - smoothstep(0.0042, 0.0056, off)) + vec3f(1.0, 0.93, 0.82) * 0.3 * exp(-off / 0.016);
    }
    let shell = (1.0 + TOP) * (1.0 + TOP) - l.near * l.near;
    if sky.show.x > 0.0 && shell > 0.0 {
        let half = sqrt(shell);
        let a = air(l.o, l.ray, max(l.middle - half, 0.0), l.middle + half);
        color = color * a.clear + shown(a.light);
    }
    return vec4f(color, (1.0 - l.on_globe) * g.globe.x);
}

// The night and the air over the map.
@fragment
fn fs_veil(in: SkyOut) -> @location(0) vec4f {
    let ray = sight(in.screen);
    // Beyond the last ground there is only its haze: it has the light of the farthest place.
    let last = FAR * 1.2 * g.eye.w;
    let t = select(last, min(-g.eye.z / ray.z, last), ray.z < -1e-3);
    var light = 1.0;
    if g.globe.x < 1.0 {
        light = daylight(g.eye.xy + ray.xy * t);
    }
    var glow = vec3f(0.0);
    var clear = 1.0;
    var whole = 1.0;
    if g.globe.x > 0.0 {
        let l = look(in.screen);
        // On the way to the plane the map no longer ends where the sphere does.
        let round = smoothstep(0.6, 1.0, g.globe.x);
        whole = mix(1.0, l.on_globe, round);
        let deep = sqrt(max(1.0 - l.near * l.near, 0.0));
        let ground = l.middle - deep;
        light = mix(light, day(dot(normalize(l.o + l.ray * ground), g.sun.xyz)), g.globe.x);
        if sky.show.x > 0.0 && l.on_globe > 0.0 {
            let start = l.middle - sqrt((1.0 + TOP) * (1.0 + TOP) - min(l.near * l.near, 1.0));
            let a = air(l.o, l.ray, max(start, 0.0), ground);
            let share = l.on_globe * round;
            // Over the middle of the map less of it than there is: names and colours come first.
            glow = shown(a.light * mix(0.22, 1.0, smoothstep(0.96, 1.0, l.near))) * share;
            clear = 1.0 - (1.0 - pow(dot(a.clear, vec3f(1.0 / 3.0)), 0.6)) * share;
        }
    }
    // Over what is there: glow + map * (1 - alpha).
    return vec4f(glow, 1.0 - (1.0 - dimmed(light) * whole) * clear);
}

struct StarOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat, either) color: vec4f,
}

// Direction in the axes of the sky (x to the point of the spring equinox, z to the pole), then brightness and size in pixels.
@vertex
fn vs_star(@builtin(vertex_index) i: u32, @location(0) to: vec3f, @location(1) look: vec2f, @location(2) color: vec3f) -> StarOut {
    let out = to.x * sky.turn.x + to.y * sky.turn.y;
    var d = vec3f(to.y * sky.turn.x - to.x * sky.turn.y, out * g.misc.x - to.z * g.misc.y, out * g.misc.y + to.z * g.misc.x);
    if sky.axes[0].w > 0.0 {
        d = vec3f(dot(to, sky.axes[0].xyz), dot(to, sky.axes[1].xyz), dot(to, sky.axes[2].xyz));
    }
    let o = (g.eye.xyz + vec3f(0.0, 0.0, g.globe.y)) / g.globe.y;
    let b = -dot(o, d);
    let near = length(o + d * b);
    let c = corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0);
    // The stars have no distance: only the direction counts.
    var clip = g.matrix * vec4f(d, 0.0);
    if clip.w <= 1e-3 || (b > 0.0 && near < 1.0) {
        return StarOut(NOWHERE, c, vec4f(0.0));
    }
    clip = vec4f(clip.xy + c * look.y * 2.0 / g.screen.xy * clip.w, 0.5 * clip.w, clip.w);
    // Air near the globe is brighter than they are.
    let air = select(1.0, smoothstep(1.0, 1.0 + TOP, near), b > 0.0 && sky.show.x > 0.0);
    return StarOut(clip, c, vec4f(color, look.x * air * g.globe.x));
}

@fragment
fn fs_star(in: StarOut) -> @location(0) vec4f {
    let r = dot(in.at, in.at);
    return vec4f(in.color.rgb, in.color.a * exp(-r * 3.5) * (1.0 - smoothstep(0.8, 1.0, r)));
}
