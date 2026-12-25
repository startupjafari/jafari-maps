// ------------------------------------------------------------- user lines --

struct StrokeOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec4f,
    // Position relative to both ends, for the joint planes.
    @location(1) rel: vec4f,
    @location(2) @interpolate(flat, either) color: vec4f,
    @location(3) @interpolate(flat, either) outline: vec4f,
    @location(4) @interpolate(flat, either) size: vec3f,
    @location(5) @interpolate(flat, either) cuts: vec4f,
}

@vertex
fn vs_stroke(@builtin(vertex_index) i: u32, @location(0) ab: vec4f, @location(1) cuts: vec4f, @location(2) color: vec4f, @location(3) outline: vec4f, @location(4) size: vec2f) -> StrokeOut {
    var out: StrokeOut;
    let a = draw.offset + ab.xy * draw.scale;
    let b = draw.offset + ab.zw * draw.scale;
    let len = max(distance(a, b), 1e-4);
    let dir = (b - a) / len;
    let c = corner(i);
    let px = max(place(mix(a, b, c.x), 0.0).clip.w / g.eye.w, 0.2) / g.misc.z;
    // User lines keep their width on the screen when the map is tilted.
    var k = max(px * g.misc.z, 1.0);
    if g.flat_map.w > 0.0 {
        k = max(1.0 + dot(mix(a, b, c.x), g.flat_map.xy), 1.0);
    }
    let half = max(size.x * k, px) / 2.0;
    let reach = half + size.y * k + px * 1.5;
    let along = mix(-reach, len + reach, c.x);
    let p = a + dir * along + vec2f(-dir.y, dir.x) * c.y * reach;
    let at = place(p, 0.0);
    out.clip = at.clip;
    out.at = vec4f(along, c.y * reach, at.clip.w, at.facing);
    if g.flat_map.w > 0.0 {
        out.at.z = 1.0 + dot(p, g.flat_map.xy);
    }
    out.rel = vec4f(p - a, p - b);
    out.color = color;
    out.outline = outline;
    out.size = vec3f(len, size.x, size.y);
    out.cuts = cuts;
    return out;
}

@fragment
fn fs_stroke(in: StrokeOut) -> @location(0) vec4f {
    let d = capsule(in.at.xy, in.size.x);
    let k = max(in.at.z / g.eye.w, 1.0);
    let half = in.size.y * k / 2.0;
    let full = half + in.size.z * k;
    let alpha = clamp((full - d.x) / d.y + 0.5, 0.0, 1.0);
    // Translucent lines must not cover a joint twice.
    let translucent = in.color.a < 0.999;
    let cut = translucent && (dot(in.rel.xy, in.cuts.xy) < 0.0 || (any(in.cuts.zw != vec2f(0.0)) && dot(in.rel.zw, in.cuts.zw) >= 0.0));
    if alpha <= 0.0 || cut || in.at.w < 0.0 {
        discard;
    }
    let inner = select(clamp((half - d.x) / d.y + 0.5, 0.0, 1.0), 1.0, in.size.z <= 0.0);
    let c = mix(in.outline, in.color, inner);
    return vec4f(haze(c.rgb, in.at.z), c.a * alpha);
}
