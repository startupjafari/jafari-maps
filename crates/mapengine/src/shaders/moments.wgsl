struct Own {
    // Of the anchor, local pixels; pixels in a world.
    offset: vec2f,
    size: f32,
    // Of the overlay.
    opacity: f32,
    // The moment that is shown, how long an event flares up, what is left of its colour afterwards, 1: no flare.
    clock: vec4f,
}

@group(2) @binding(0) var<uniform> own: Own;

struct Out {
    @builtin(position) clip: vec4f,
    // Pixels from the middle.
    @location(0) at: vec2f,
    // Radius of the disc and of the wave, strength of the wave.
    @location(1) @interpolate(flat, either) size: vec3f,
    @location(2) @interpolate(flat, either) color: vec4f,
}

@vertex
fn vs_moment(@builtin(vertex_index) i: u32, @location(0) spot: vec4f, @location(1) flare: f32, @location(2) color: vec4f) -> Out {
    // Since it happened, in flares.
    let age = (own.clock.x - spot.z) / own.clock.y;
    if age < 0.0 {
        return Out(NOWHERE, vec2f(0.0), vec3f(0.0), vec4f(0.0));
    }
    let k = select(clamp(age, 0.0, 1.0), 1.0, own.clock.w > 0.5);
    let p = own.offset + spot.xy * own.size;
    let at = place(p, 0.0);
    // The disc jumps up a little larger than it stays.
    let up = 1.0 - pow(1.0 - min(k * 4.0, 1.0), 3.0);
    let r = spot.w * up * (1.0 + 0.8 * (1.0 - k) * step(0.001, 1.0 - k));
    let wave = flare * (1.0 - pow(1.0 - k, 2.5));
    let strong = (1.0 - k) * step(0.001, flare);
    let half = max(r, wave * step(0.001, strong)) + 1.5;
    let c = corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0);
    let rel = c * half;
    var clip = at.clip;
    clip.x += rel.x / g.screen.x * 2.0 * clip.w;
    clip.y -= rel.y / g.screen.y * 2.0 * clip.w;
    // It fades towards the edge of the globe and in the distance.
    let seen = smoothstep(0.0, 0.12, at.facing) * clear(clip.w);
    if seen <= 0.0 || clip.w <= 0.0 {
        return Out(NOWHERE, vec2f(0.0), vec3f(0.0), vec4f(0.0));
    }
    let left = mix(1.0, own.clock.z, smoothstep(1.0, 6.0, select(age, 6.0, own.clock.w > 0.5)));
    clip.z = 0.5 * clip.w;
    return Out(clip, rel, vec3f(r, wave, strong), vec4f(color.rgb, color.a * left * seen * own.opacity));
}

@fragment
fn fs_moment(in: Out) -> @location(0) vec4f {
    let ratio = g.misc.z;
    let far = length(in.at);
    let disc = clamp(0.5 - (far - in.size.x) * ratio, 0.0, 1.0);
    // A thin dark edge parts discs that lie on each other.
    let rim = clamp(0.5 - (far - in.size.x - 0.8) * ratio, 0.0, 1.0) - disc;
    let into = far / max(in.size.y, 0.001);
    let ring = clamp(0.5 - (abs(far - in.size.y + 1.0) - 1.0) * ratio, 0.0, 1.0);
    let wave = in.size.z * max(ring, 0.42 * into * into * step(into, 1.0));
    let a = max(disc, wave);
    let bright = mix(in.color.rgb, vec3f(1.0), 0.55 * in.size.z * disc);
    let dark = 0.55 * rim * (1.0 - a);
    return vec4f(bright * a + vec3f(0.03, 0.05, 0.1) * dark, a + dark) * in.color.a;
}
