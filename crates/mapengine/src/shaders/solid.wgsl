// -------------------------------------------------------------- buildings --

struct MeshOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    @location(1) color: vec4f,
    @location(2) depth: f32,
}

fn mesh_color(height_row: vec2u, normal: vec4f) -> vec4f {
    let row = rows[min(height_row.y, ROWS - 1u)];
    let metres = f32(height_row.x) / 10.0;
    let grow = g.misc.w;
    // Light from the north-west, fixed to the ground.
    let light = normalize(vec2f(-0.45, -0.9));
    let sun = dot(normal.xy, light) * 0.5 + 0.5;
    let foot = mix(0.72, 1.0, normal.w);
    let wall = mix(g.wall.rgb, row.ink.rgb * 1.12, sun * sun * 0.95) * foot;
    let roof = row.ink.rgb * (1.0 + 0.22 * grow * smoothstep(8.0, 120.0, metres) * g.more.z);
    return vec4f(select(wall, roof, normal.z > 0.5), row.ink.a);
}

@vertex
fn vs_mesh(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f) -> MeshOut {
    let p = vec2f(pos);
    let color = mesh_color(height_row, normal);
    let metres = f32(height_row.x) / 10.0;
    let at = place(draw.offset + p * draw.scale, metres * g.more.x * g.misc.w);
    return MeshOut(select(NOWHERE, at.clip, color.a > 0.0), p, color, at.clip.w);
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    if outside(in.tile, pixel, in.color.a) {
        discard;
    }
    return vec4f(haze(in.color.rgb, in.depth), in.color.a);
}

@vertex
fn vs_raised(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i) -> MeshOut {
    let p = vec2f(pos);
    let color = mesh_color(height_row, normal);
    var floor_height = ground(draw.relief.xy + vec2f(foot) * draw.relief.z);
    if height_row.x == 0u {
        // Walls reach down to the ground on the lower side of a slope.
        floor_height = min(floor_height, ground(draw.relief.xy + p * draw.relief.z));
    }
    let h = (floor_height - g.relief.x) * g.relief.y + f32(height_row.x) / 10.0 * g.more.x * g.misc.w;
    let clip = g.matrix * vec4f(draw.offset + p * draw.scale, h, 1.0);
    return MeshOut(select(NOWHERE, clip, color.a > 0.0), p, color, clip.w);
}
