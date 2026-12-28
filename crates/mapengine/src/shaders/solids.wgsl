struct Own {
    offset: vec2f,
    scale: f32,
    opacity: f32,
}

@group(2) @binding(0) var<uniform> own: Own;

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
    @location(1) depth: vec2f,
}

@vertex
fn vs_solid(@location(0) pos: vec3f, @location(1) color: vec4f, @location(2) floor: f32) -> Out {
    let p = own.offset + pos.xy * own.scale;
    let at = bent(p, above(floor, pos.z));
    return Out(at.clip, color, vec2f(at.clip.w, bent(p, above(floor, 0.0)).seen));
}

@fragment
fn fs_solid(in: Out) -> @location(0) vec4f {
    if in.depth.y < 0.0 {
        discard;
    }
    return vec4f(haze(in.color.rgb, in.depth.x), in.color.a * own.opacity);
}

// Only the depth: through a translucent body its own back must not show.
@fragment
fn fs_depth(in: Out) -> @location(0) vec4f {
    if in.depth.y < 0.0 {
        discard;
    }
    return vec4f(0.0);
}
