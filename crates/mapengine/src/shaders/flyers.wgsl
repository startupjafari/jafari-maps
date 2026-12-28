struct Out {
    @builtin(position) clip: vec4f,
    // Pixels from the middle, y ahead.
    @location(0) at: vec2f,
    @location(1) @interpolate(flat, either) size: vec3f,
    @location(2) @interpolate(flat, either) color: vec4f,
}

@vertex
fn vs_flyer(@builtin(vertex_index) i: u32, @location(0) place: vec4f, @location(1) look: vec3f, @location(2) color: vec4f) -> Out {
    let c = corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0);
    // Room for the edge and the glow.
    let p = c * (look.x * 1.25 + 3.0);
    let ahead = place.zw;
    let side = vec2f(ahead.y, -ahead.x);
    let q = place.xy + (side * p.x + ahead * p.y) * vec2f(1.0, -1.0);
    let at = q / g.screen.xy * 2.0 - 1.0;
    return Out(vec4f(at.x, -at.y, 0.5, 1.0), p, look, color);
}

fn bar(p: vec2f, a: vec2f, b: vec2f, thick: vec2f) -> f32 {
    let d = b - a;
    let t = clamp(dot(p - a, d) / dot(d, d), 0.0, 1.0);
    return length(p - a - d * t) - mix(thick.x, thick.y, t);
}

fn box(p: vec2f, half: vec2f) -> f32 {
    let d = abs(p) - half;
    return length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0);
}

@fragment
fn fs_flyer(in: Out) -> @location(0) vec4f {
    let size = in.size.x;
    let shape = i32(in.size.y + 0.5);
    let ratio = g.misc.z;
    let p = vec2f(abs(in.at.x), in.at.y) / size;
    var d = length(p) - 1.0;
    var edge = 1.0;
    var glow = 0.0;
    if shape == 1 {
        // A body between two wings with cells.
        d = min(box(p, vec2f(0.2, 0.3)), box(p - vec2f(0.68, 0.0), vec2f(0.32, 0.2)));
        d = min(d, box(p, vec2f(0.5, 0.05)));
    } else if shape == 2 {
        d = bar(p, vec2f(0.0, -0.82), vec2f(0.0, 0.86), vec2f(0.08, 0.13));
        d = min(d, bar(p, vec2f(0.0, 0.2), vec2f(0.94, -0.26), vec2f(0.17, 0.06)));
        d = min(d, bar(p, vec2f(0.0, -0.74), vec2f(0.36, -0.92), vec2f(0.1, 0.05)));
    } else if shape == 3 {
        edge = 0.0;
    } else if shape == 4 {
        d = abs(length(p) - 1.0) - 1.0 / size;
    } else if shape == 5 {
        // Straight sides, a pointed bow and a flat stern.
        let q = vec2f(p.x, p.y);
        let bow = dot(q - vec2f(0.0, 1.0), normalize(vec2f(0.66, 0.4)));
        d = max(max(q.x - 0.38, bow), -0.9 - q.y);
    } else {
        glow = exp(-dot(p, p) * 0.9) * 0.35 * g.more.z;
        edge = 1.0 - step(0.5, g.more.z);
    }
    d = d * size;
    let core = clamp(0.5 - d * ratio, 0.0, 1.0);
    let rim = clamp(0.5 - (d - 1.2) * ratio, 0.0, 1.0) * edge * 0.75;
    let k = in.size.z * in.color.a;
    let a = max(core, glow);
    let below = rim * (1.0 - a);
    let dark = vec3f(0.03, 0.05, 0.1);
    return vec4f(in.color.rgb * a + dark * below, a + below) * k;
}
