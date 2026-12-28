// ------------------------------------------------------------------ areas --

struct AreaOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    @location(1) @interpolate(flat, either) color: vec4f,
    @location(2) depth: vec2f,
}

@vertex
fn vs_area(@location(0) pos: vec2i, @location(1) row: vec2u) -> AreaOut {
    let p = vec2f(pos);
    let color = rows[min(row.x, ROWS - 1u)].ink;
    let at = place(draw.offset + p * draw.scale, 0.0);
    return AreaOut(select(NOWHERE, at.clip, color.a > 0.0), p, color, vec2f(at.clip.w, at.facing));
}

@vertex
fn vs_user_area(@location(0) pos: vec2f, @location(1) color: vec4f) -> AreaOut {
    let at = place(draw.offset + pos * draw.scale, 0.0);
    return AreaOut(at.clip, vec2f(0.0), color, vec2f(at.clip.w, at.facing));
}

@fragment
fn fs_area(in: AreaOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    if outside(in.tile, pixel, in.color.a) || in.depth.y < 0.0 {
        discard;
    }
    return vec4f(haze(in.color.rgb, in.depth.x), in.color.a);
}
