// --------------------------------------------------------------- pictures --

@group(1) @binding(0) var picture: texture_2d<f32>;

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

// Light of its own where the Sun is down, added to what is there.

struct LightsOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
    @location(2) inside: vec4f,
    @location(3) at: vec2f,
}

@vertex
fn vs_lights(@location(0) pos: vec4i) -> LightsOut {
    let p = clamp(vec2f(pos.xy), draw.clip.xy, draw.clip.zw);
    let local = draw.offset + p * draw.scale;
    let at = place(local, 0.0);
    return LightsOut(at.clip, draw.relief.xy + p * draw.relief.z, vec2f(at.clip.w, at.facing),
        vec4f(p - draw.bounds.xy, draw.bounds.zw - p) * draw.relief.w, local);
}

@fragment
fn fs_lights(in: LightsOut) -> @location(0) vec4f {
    let c = textureSampleLevel(picture, smooth_sampler, in.uv, 0.0);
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
    let lamp = smoothstep(0.08, 0.4, max(c.r, max(c.g, c.b)));
    return vec4f(c.rgb * lamp * shine, 0.0);
}
