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
