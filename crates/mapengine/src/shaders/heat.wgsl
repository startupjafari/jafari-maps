struct Own {
    offset: vec2f,
    // Of the picture, local pixels.
    size: vec2f,
    // Opacity, softness of the edge.
    look: vec4f,
}

@group(2) @binding(0) var<uniform> own: Own;
@group(2) @binding(1) var values: texture_2d<f32>;
@group(2) @binding(2) var ramp: texture_2d<f32>;

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) depth: vec2f,
}

// The globe is bent: many small cells.
const CELLS: u32 = 48u;

@vertex
fn vs_heat(@builtin(vertex_index) i: u32) -> Out {
    let cell = i / 6u;
    let c = corner(i % 6u);
    let uv = (vec2f(f32(cell % CELLS), f32(cell / CELLS)) + vec2f(c.x, c.y * 0.5 + 0.5)) / f32(CELLS);
    let at = place(own.offset + uv * own.size, 0.0);
    return Out(at.clip, uv, vec2f(at.clip.w, at.facing));
}

@fragment
fn fs_heat(in: Out) -> @location(0) vec4f {
    if in.depth.y < 0.0 {
        discard;
    }
    let v = textureSampleLevel(values, smooth_sampler, in.uv, 0.0).r;
    let c = textureSampleLevel(ramp, smooth_sampler, vec2f((v * 255.0 + 0.5) / 256.0, 0.5), 0.0);
    let near = min(in.uv, 1.0 - in.uv);
    let edge = select(1.0, smoothstep(0.0, own.look.y, min(near.x, near.y)), own.look.y > 0.0);
    // Where there is little the map shows through.
    return vec4f(c.rgb, c.a * smoothstep(0.01, 0.2, v) * edge * own.look.x * clear(in.depth.x));
}
