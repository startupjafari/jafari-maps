struct Own {
    color: vec4f,
    // Width in pixels, strength of the rim.
    size: vec4f,
}

@group(2) @binding(0) var<uniform> own: Own;

struct Out {
    @builtin(position) clip: vec4f,
    // Pixels from the middle, opacity, seen or behind the globe, depth.
    @location(0) at: vec4f,
    // Half the width.
    @location(1) half: f32,
}

@vertex
fn vs_wind(@builtin(vertex_index) i: u32, @location(0) ab: vec4f, @location(1) heights: vec2f, @location(2) look: vec4f) -> Out {
    let c = corner(i);
    let a = bent(ab.xy, heights.x);
    let b = bent(ab.zw, heights.y);
    let half = own.size.x * (0.5 + look.z);
    let none = vec4f(0.0, 0.0, 0.0, -1.0);
    let s = band(a.clip, b.clip, none, none, c, half + 2.0);
    return Out(s.clip, vec4f(s.across, mix(look.x, look.y, s.along), mix(a.seen, b.seen, s.along), s.clip.w), half);
}

@fragment
fn fs_wind(in: Out) -> @location(0) vec4f {
    if in.at.z <= 0.0 {
        discard;
    }
    let d = abs(in.at.x);
    let ratio = g.misc.z;
    let core = clamp((in.half - d) * ratio + 0.5, 0.0, 1.0) * own.color.a;
    // Of the colour of the ground: seen on forests, snow and pictures alike.
    let rim = (1.0 - smoothstep(in.half, in.half + 1.6, d)) * own.size.y * (1.0 - core);
    let k = in.at.y * clear(in.at.w);
    return vec4f(own.color.rgb * core + g.land.rgb * rim, core + rim) * k;
}
