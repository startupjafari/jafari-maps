// ----------------------------------------------------------------- labels --

struct QuadOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) rel: vec2f,
    @location(2) @interpolate(flat, either) half_size: vec2f,
    @location(3) @interpolate(flat, either) color: vec4f,
    @location(4) @interpolate(flat, either) edge: vec4f,
    @location(5) @interpolate(flat, either) shape: vec3f,
}

const ATLAS = vec2f(1024.0, 2048.0);

@vertex
fn vs_quad(@builtin(vertex_index) i: u32, @location(0) center_half: vec4f, @location(1) turn: vec2f, @location(2) uv: vec4u, @location(3) color: vec4f, @location(4) edge: vec4f, @location(5) shape: vec3f) -> QuadOut {
    let c = corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0);
    // Boxes get a border for antialiasing.
    let half = center_half.zw + shape.z;
    let r = c * half;
    let p = center_half.xy + vec2f(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x);
    var out: QuadOut;
    out.clip = vec4f(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    out.uv = (vec2f(uv.xy) + (c * 0.5 + 0.5) * vec2f(uv.zw)) / ATLAS;
    out.rel = r;
    out.half_size = center_half.zw;
    out.color = color;
    out.edge = edge;
    out.shape = shape;
    return out;
}

@fragment
fn fs_quad(in: QuadOut) -> @location(0) vec4f {
    let value = textureSampleLevel(atlas, smooth_sampler, in.uv, 0.0).r;
    if in.shape.z > 1.5 {
        let far = length(in.rel);
        let thick = in.shape.y * 0.5;
        var d = abs(far - in.half_size.x + thick) - thick;
        if in.shape.x < 3.1415927 {
            // From the straight cut at the end of the arc.
            let past = atan2(abs(in.rel.x), -in.rel.y) - in.shape.x;
            d = max(d, far * sin(clamp(past, -1.5707963, 1.5707963)));
        }
        return vec4f(in.color.rgb, in.color.a * clamp(0.5 - d * g.misc.z, 0.0, 1.0));
    }
    if in.shape.z > 0.5 {
        let q = abs(in.rel) - in.half_size + in.shape.x;
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - in.shape.x;
        let alpha = clamp(0.5 - d * g.misc.z, 0.0, 1.0);
        let inner = clamp(0.5 - (d + in.shape.y) * g.misc.z, 0.0, 1.0);
        let c = mix(in.edge, in.color, inner);
        return vec4f(c.rgb, c.a * alpha);
    }
    // Signed distance to the outline in device pixels, positive inside.
    let d = (value - 0.5) * in.shape.x * g.misc.z;
    if in.shape.y > 0.0 {
        let w = in.shape.y * g.misc.z;
        return vec4f(in.color.rgb, in.color.a * smoothstep(-w - 0.7, -w * 0.45, d));
    }
    return vec4f(in.color.rgb, in.color.a * clamp(d + 0.5, 0.0, 1.0));
}
