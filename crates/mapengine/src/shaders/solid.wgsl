// -------------------------------------------------------------- buildings --

struct MeshOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    @location(1) color: vec4f,
    @location(2) depth: f32,
}

fn wall_ink(paint: vec4f) -> vec3f {
    return mix(g.wall.rgb, paint.rgb * 0.8, paint.a);
}

// `paint`: a colour of its own and how much of it there is.
fn mesh_color(height_row: vec2u, normal: vec4f, paint: vec4f) -> vec4f {
    let row = rows[min(height_row.y, ROWS - 1u)];
    let ink = mix(row.ink.rgb, paint.rgb, paint.a);
    let metres = f32(height_row.x) / 10.0;
    let grow = g.misc.w;
    // Light from the north-west, fixed to the ground.
    let light = normalize(vec2f(-0.45, -0.9));
    let sun = dot(normal.xy, light) * 0.5 + 0.5;
    let foot = mix(0.72, 1.0, normal.w);
    let wall = mix(wall_ink(paint), ink * 1.12, sun * sun * 0.95) * foot;
    let roof = ink * (1.0 + 0.22 * grow * smoothstep(8.0, 120.0, metres) * g.more.z);
    return vec4f(select(wall, roof, normal.z > 0.5), row.ink.a);
}

// Height over the plane of the centre, pixels.
fn mesh_height(height_row: vec2u) -> f32 {
    return f32(height_row.x) / 10.0 * g.more.x * g.misc.w;
}

fn raised_height(pos: vec2f, height_row: vec2u, foot: vec2f) -> f32 {
    var floor_height = ground(draw.relief.xy + foot * draw.relief.z);
    if height_row.x == 0u {
        // Walls reach down to the ground on the lower side of a slope.
        floor_height = min(floor_height, ground(draw.relief.xy + pos * draw.relief.z));
    }
    return (floor_height - g.relief.x) * g.relief.y + mesh_height(height_row);
}

fn mesh_out(p: vec2f, height_row: vec2u, normal: vec4f, paint: vec4f) -> MeshOut {
    let color = mesh_color(height_row, normal, paint);
    let at = place(draw.offset + p * draw.scale, mesh_height(height_row));
    return MeshOut(select(NOWHERE, at.clip, color.a > 0.0), p, color, at.clip.w);
}

fn raised_out(p: vec2f, height_row: vec2u, normal: vec4f, foot: vec2f, paint: vec4f) -> MeshOut {
    let color = mesh_color(height_row, normal, paint);
    let clip = g.matrix * vec4f(draw.offset + p * draw.scale, raised_height(p, height_row, foot), 1.0);
    return MeshOut(select(NOWHERE, clip, color.a > 0.0), p, color, clip.w);
}

@vertex
fn vs_mesh(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f) -> MeshOut {
    return mesh_out(vec2f(pos), height_row, normal, vec4f(0.0));
}

@vertex
fn vs_mesh_painted(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(4) paint: vec4f) -> MeshOut {
    return mesh_out(vec2f(pos), height_row, normal, paint);
}

@vertex
fn vs_raised(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i) -> MeshOut {
    return raised_out(vec2f(pos), height_row, normal, vec2f(foot), vec4f(0.0));
}

@vertex
fn vs_raised_painted(@location(0) pos: vec2i, @location(1) height_row: vec2u, @location(2) normal: vec4f, @location(3) foot: vec2i, @location(4) paint: vec4f) -> MeshOut {
    return raised_out(vec2f(pos), height_row, normal, vec2f(foot), paint);
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    if outside(in.tile, pixel, in.color.a) {
        discard;
    }
    return vec4f(haze(in.color.rgb, in.depth), in.color.a);
}
