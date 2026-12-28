// Another body on the sky of this one: a lit disc without any details, because nobody has told what they are.

struct Orb {
    // Direction to its centre in the axes of the map, sine of the angle of its radius.
    to: vec4f,
    // Direction from it to the Sun, along the axes `right`, `up` and to the eye.
    light: vec4f,
    // Across the direction to it, on the side of the Sun.
    right: vec4f,
    up: vec4f,
    // Light of its day.
    color: vec4f,
}

@group(2) @binding(0) var<uniform> orb: Orb;

struct OrbOut {
    @builtin(position) clip: vec4f,
    // In its radii from its centre.
    @location(0) at: vec2f,
    @location(1) screen: vec2f,
}

@vertex
fn vs_orb(@builtin(vertex_index) i: u32) -> OrbOut {
    let size = orb.to.w + 3.0 / g.eye.w;
    let c = (corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0)) * size;
    let clip = g.matrix * vec4f(orb.to.xyz + orb.right.xyz * c.x + orb.up.xyz * c.y, 0.0);
    if clip.w <= 1e-3 {
        return OrbOut(NOWHERE, c, vec2f(0.0));
    }
    let p = clip.xy / clip.w;
    return OrbOut(vec4f(p, 0.5, 1.0), c / orb.to.w, vec2f(p.x + 1.0, 1.0 - p.y) * 0.5 * g.screen.xy);
}

@fragment
fn fs_orb(in: OrbOut) -> @location(0) vec4f {
    let r = length(in.at);
    let disc = clamp((1.0 - r) / max(fwidth(r), 1e-5) + 0.5, 0.0, 1.0);
    // Behind the globe it has gone down.
    let ray = normalize(sight(in.screen));
    let o = (g.eye.xyz + vec3f(0.0, 0.0, g.globe.y)) / g.globe.y;
    let b = -dot(o, ray);
    let near = length(o + ray * b);
    let over = select(1.0, clamp((near - 1.0) / max(fwidth(near), 1e-7) + 0.5, 0.0, 1.0), b > 0.0);
    let n = vec3f(in.at, sqrt(max(1.0 - r * r, 0.0)));
    let light = max(dot(n, orb.light.xyz), 0.0);
    return vec4f(orb.color.rgb * pow(light, 1.0 / 2.2), disc * over * g.globe.x * orb.color.a);
}
