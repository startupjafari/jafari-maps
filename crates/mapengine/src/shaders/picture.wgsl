// --------------------------------------------------------------- pictures --

@group(1) @binding(0) var picture: texture_2d<f32>;

struct Reach {
    at: vec2f,
    // Where its corner stands: far enough beyond the pole that the ring of the corners there leaves no hole for a
    // sample. Not further: the software driver of Mesa crashes on sheets that end in a perfect point.
    far: vec2f,
    // The colour of a pole and how much of it is there.
    pole: vec4f,
    cap: f32,
}

fn reach(p: vec2f) -> Reach {
    var at = draw.offset + p * draw.scale;
    if draw.poles[0].x < 0.0 || g.globe.x <= 0.0 {
        return Reach(at, at, vec4f(0.0), 0.0);
    }
    // The last row of the grid ends at the pole instead of at 85 degrees.
    let y = g.globe.w + at.y / g.globe.z;
    let end = step(1.0 - 2e-6, y) - step(y, 2e-6);
    at.y += end * g.globe.z;
    return Reach(at, at + vec2f(0.0, end * g.globe.z), select(draw.poles[1], draw.poles[0], y < 0.5), abs(end));
}

struct PictureOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
    // Distances to the bounds of the layer, 1 = the width of the soft edge.
    @location(2) inside: vec4f,
    @location(3) pole: vec4f,
    @location(4) cap: f32,
    @location(5) at: vec2f,
}

@vertex
fn vs_picture(@location(0) pos: vec4i) -> PictureOut {
    // The grid may be cut at the bounds of the layer without a seam.
    let p = clamp(vec2f(pos.xy), draw.clip.xy, draw.clip.zw);
    let on = reach(p);
    let at = place(on.far, 0.0);
    return PictureOut(at.clip, draw.relief.xy + p * draw.relief.z, vec2f(at.clip.w, at.facing),
        vec4f(p - draw.bounds.xy, draw.bounds.zw - p) * draw.relief.w, on.pole, on.cap, on.at);
}

@fragment
fn fs_picture(in: PictureOut) -> @location(0) vec4f {
    // Colours are stored multiplied by their opacity.
    let c = mix(textureSampleLevel(picture, smooth_sampler, in.uv, 0.0), in.pole, in.cap);
    if in.depth.y < 0.0 || c.a <= 0.0 || (g.more.w > 1.5 && !beyond(in.at)) {
        discard;
    }
    // The data ends here, the ground does not: no hard step between them.
    let near = min(min(in.inside.x, in.inside.y), min(in.inside.z, in.inside.w));
    return vec4f(haze(c.rgb / c.a, in.depth.x), c.a * draw.opacity * smoothstep(0.0, 1.0, near));
}

// Light of its own where the Sun is down, added to what is there.

struct LightsOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
    @location(2) inside: vec4f,
    @location(3) at: vec2f,
    @location(4) pole: vec4f,
    @location(5) cap: f32,
}

@vertex
fn vs_lights(@location(0) pos: vec4i) -> LightsOut {
    let p = clamp(vec2f(pos.xy), draw.clip.xy, draw.clip.zw);
    let on = reach(p);
    let at = place(on.far, 0.0);
    return LightsOut(at.clip, draw.relief.xy + p * draw.relief.z, vec2f(at.clip.w, at.facing),
        vec4f(p - draw.bounds.xy, draw.bounds.zw - p) * draw.relief.w, on.at, on.pole, on.cap);
}

@fragment
fn fs_lights(in: LightsOut) -> @location(0) vec4f {
    let c = mix(textureSampleLevel(picture, smooth_sampler, in.uv, 0.0), in.pole, in.cap);
    let light = daylight(in.at);
    if in.depth.y < 0.0 || light >= 1.0 {
        discard;
    }
    let near = min(min(in.inside.x, in.inside.y), min(in.inside.z, in.inside.w));
    var shine = (1.0 - light) * draw.opacity * smoothstep(0.0, 1.0, near);
    if g.flat_map.w > 0.0 {
        // The night falls on the raised surface after its pictures are ready.
        shine /= 1.0 - dimmed(light);
    } else {
        // As everything far away they go down in the haze.
        shine *= 1.0 - smoothstep(FAR * 0.55, FAR * 0.98, in.depth.x / g.eye.w) * (1.0 - g.globe.x);
    }
    // Dark parts are the ground in the moonlight, not lights: the map has a ground of its own.
    // What reaches the poles is drawn, not photographed: all of it is light.
    let lamp = max(smoothstep(0.08, 0.4, max(c.r, max(c.g, c.b))), step(0.0, draw.poles[0].x));
    return vec4f(c.rgb * lamp * shine, 0.0);
}
