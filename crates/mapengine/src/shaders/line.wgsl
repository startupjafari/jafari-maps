// ------------------------------------------------------------------ lines --

struct LineOut {
    @builtin(position) clip: vec4f,
    @location(0) tile: vec2f,
    // Along and across the segment, view depth, facing.
    @location(1) at: vec4f,
    @location(2) @interpolate(flat, either) color: vec4f,
    // Length, half width, dash, gap.
    @location(3) @interpolate(flat, either) size: vec4f,
    @location(4) @interpolate(flat, either) flags: u32,
    @location(5) @interpolate(flat, either) start: f32,
    @location(6) @interpolate(flat, either) mark: vec4f,
}

fn line(i: u32, a_unit: vec2f, b_unit: vec2f, row_flags: vec2u, start: f32, casing: bool) -> LineOut {
    var out: LineOut;
    out.clip = NOWHERE;
    let row = rows[min(row_flags.x, ROWS - 1u)];
    var color = row.ink;
    var width = row.size.x;
    // A gap without dashes marks a translucent class, see style.rs.
    let whole = row.size.z <= 0.0 && row.size.w > 0.0;
    if casing {
        color = row.casing;
        width += 2.0 * row.size.y;
        if row.size.y <= 0.0 {
            return out;
        }
    }
    if color.a <= 0.0 || width <= 0.0 {
        return out;
    }
    let a = draw.offset + a_unit * draw.scale;
    let b = draw.offset + b_unit * draw.scale;
    let len = max(distance(a, b), 1e-4);
    let dir = (b - a) / len;
    let c = corner(i);
    // One device pixel measured on the ground at this end.
    let px = max(place(mix(a, b, c.x), 0.0).clip.w / g.eye.w, 0.2) / g.misc.z;
    // Hairlines keep a full pixel and lose opacity instead.
    let thin = min(width / px, 1.0);
    let half = max(width, px) / 2.0;
    let reach = half + px * 1.5;
    let along = mix(-reach, len + reach, c.x);
    let across = c.y * reach;
    let p = a + dir * along + vec2f(-dir.y, dir.x) * across;
    let at = place(p, 0.0);
    out.clip = at.clip;
    out.tile = (p - draw.offset) / draw.scale;
    out.at = vec4f(along, across, at.clip.w, at.facing);
    out.color = vec4f(color.rgb, color.a * thin);
    out.size = vec4f(len, half, select(row.size.zw, vec2f(0.0), casing));
    out.flags = row_flags.y | select(0u, 32768u, whole);
    out.start = start * draw.scale;
    out.mark = vec4f(mix(color.rgb, row.casing.rgb, 1.0), select(0.0, 1.0, !casing));
    return out;
}

@vertex
fn vs_line(@builtin(vertex_index) i: u32, @location(0) ab: vec4i, @location(1) row_flags: vec2u, @location(2) start: f32) -> LineOut {
    let p = vec4f(ab);
    return line(i, p.xy, p.zw, row_flags, start, false);
}

@vertex
fn vs_casing(@builtin(vertex_index) i: u32, @location(0) ab: vec4i, @location(1) row_flags: vec2u, @location(2) start: f32) -> LineOut {
    let p = vec4f(ab);
    return line(i, p.xy, p.zw, row_flags, start, true);
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4f {
    let pixel = fwidth(in.tile);
    let len = in.size.x;
    let half = in.size.y;
    let d = capsule(in.at.xy, len);
    let gx = max(length(vec2f(dpdx(in.at.x), dpdy(in.at.x))), 1e-4);
    var alpha = clamp((half - d.x) / d.y + 0.5, 0.0, 1.0);
    if (in.flags & 1u) != 0u {
        alpha *= clamp(in.at.x / gx + 0.5, 0.0, 1.0);
    }
    if (in.flags & 2u) != 0u {
        alpha *= clamp((len - in.at.x) / gx + 0.5, 0.0, 1.0);
    }
    if in.size.z > 0.0 {
        let period = in.size.z + in.size.w;
        let s = in.start + clamp(in.at.x, 0.0, len);
        let m = s - floor(s / period) * period;
        alpha *= clamp((in.size.z / 2.0 - abs(m - in.size.z / 2.0)) / gx + 0.5, 0.0, 1.0);
    }
    // Pieces of a translucent line must not cover their joint twice.
    if (in.flags & 32768u) != 0u && (in.at.x < 0.0 || in.at.x >= len) {
        discard;
    }
    var rgb = in.color.rgb;
    // Chevrons on one-way streets.
    if (in.flags & 12u) != 0u && in.mark.a > 0.0 && half > 4.5 {
        let period = 140.0;
        var s = in.start + in.at.x;
        s = s - floor(s / period) * period - period / 2.0;
        s *= select(-1.0, 1.0, (in.flags & 4u) != 0u);
        let arm = min(half * 0.42, 4.0);
        let y = abs(in.at.y);
        let e = abs(s + y) * 0.7071;
        let ink = clamp((1.0 - e) / gx + 0.5, 0.0, 1.0) * clamp((arm - y) / gx + 0.5, 0.0, 1.0);
        rgb = mix(rgb, in.mark.rgb, ink * smoothstep(4.5, 6.0, half));
    }
    if alpha <= 0.0 || outside(in.tile, pixel, in.color.a) || in.at.w < 0.0 {
        discard;
    }
    return vec4f(haze(rgb, in.at.z), in.color.a * alpha);
}
