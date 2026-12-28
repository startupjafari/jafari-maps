// ---------------------------------------------------- the ground of bodies --
// Pictures of the ground may be older than the frame: each knows where it was taken from, see render/draped.rs.

struct Draped {
    // Two rows for every picture: where a place of the ground is in it, 0..1.
    rows: array<vec4f, 8>,
    // Of every picture: there is one; it is among the small ones.
    state: array<vec4f, 4>,
}

@group(2) @binding(1) var quick_layers: texture_2d_array<f32>;
@group(2) @binding(2) var<uniform> draped: Draped;

struct DrapedOut {
    @builtin(position) clip: vec4f,
    // From the centre of the map: as `turned` tells, or pixels of the plane.
    @location(0) at: vec3f,
    @location(1) depth: f32,
}

// Height of a corner of the grid. On an edge with a tile of larger cells it lies on their side: else there would be a crack
// between the two, and mountains are high here. `draw.bounds`: how many times larger they are at the left, upper, right and
// lower edge.
fn stitched(p: vec2f) -> f32 {
    var cell = 0.0;
    var along = vec2f(0.0);
    if p.x <= 0.0 || p.x >= 4096.0 {
        cell = select(draw.bounds.z, draw.bounds.x, p.x <= 0.0) * 64.0;
        along = vec2f(0.0, 1.0);
    }
    if p.y <= 0.0 || p.y >= 4096.0 {
        let other = select(draw.bounds.w, draw.bounds.y, p.y <= 0.0) * 64.0;
        if other > cell {
            cell = other;
            along = vec2f(1.0, 0.0);
        }
    }
    if cell <= 64.0 {
        return ground(draw.relief.xy + p * draw.relief.z);
    }
    let at = dot(p, along) / cell;
    let a = p + along * (floor(at) * cell - dot(p, along));
    let b = p + along * (min(ceil(at) * cell, 4096.0) - dot(p, along));
    return mix(ground(draw.relief.xy + a * draw.relief.z), ground(draw.relief.xy + b * draw.relief.z), fract(at));
}

@vertex
fn vs_draped(@location(0) pos: vec4i) -> DrapedOut {
    let p = vec2f(pos.xy);
    let at = draw.offset + p * draw.scale;
    let h = (stitched(p) - g.relief.x) * g.relief.y;
    let up = h - f32(pos.z) * abs(draw.relief.w);
    let clip = place(at, up).clip;
    if g.globe.x > 0.0 {
        return DrapedOut(clip, turned(at).at, clip.w);
    }
    return DrapedOut(clip, vec3f(at, 0.0), clip.w);
}

@fragment
fn fs_draped(in: DrapedOut) -> @location(0) vec4f {
    let dx = dpdx(in.at);
    let dy = dpdy(in.at);
    // The finest picture that has this place; the farthest one is stretched when none has it.
    var n = 3;
    for (var i = 0; i < 4; i++) {
        let uv = vec2f(dot(draped.rows[2 * i].xyz, in.at) + draped.rows[2 * i].w, dot(draped.rows[2 * i + 1].xyz, in.at) + draped.rows[2 * i + 1].w);
        if draped.state[i].x > 0.0 && all(abs(uv - 0.5) < vec2f(0.4985)) {
            n = i;
            break;
        }
    }
    let u = draped.rows[2 * n];
    let v = draped.rows[2 * n + 1];
    let uv = vec2f(dot(u.xyz, in.at) + u.w, dot(v.xyz, in.at) + v.w);
    let across = vec2f(dot(u.xyz, dx), dot(v.xyz, dx));
    let along = vec2f(dot(u.xyz, dy), dot(v.xyz, dy));
    // As in `fs_ground`.
    let long = select(along, across, dot(across, across) > dot(along, along)) / 4.0;
    var c = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let t = uv + long * (f32(i) - 1.5);
        if draped.state[n].y > 0.0 {
            c += textureSampleLevel(quick_layers, smooth_sampler, t, n, 0.0).rgb;
        } else {
            c += textureSampleLevel(flat_layers, smooth_sampler, t, n, 0.0).rgb;
        }
    }
    return vec4f(haze(c / 4.0, in.depth), 1.0);
}
