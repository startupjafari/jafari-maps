struct Own {
    offset: vec2f,
    scale: f32,
    opacity: f32,
    outline: vec4f,
    // Width of the outline, growth of the columns.
    size: vec4f,
}

@group(2) @binding(0) var<uniform> own: Own;

struct FlatOut {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
    // 0 on the edge, 1 in the middle.
    @location(1) middle: f32,
    @location(2) depth: vec2f,
}

@vertex
fn vs_flat(@location(0) pos: vec3f, @location(1) color: vec4f) -> FlatOut {
    let at = place(own.offset + pos.xy * own.scale, 0.0);
    return FlatOut(at.clip, color, pos.z, vec2f(at.clip.w, at.facing));
}

// Device pixels to the edge, and from it to the middle.
fn inside(middle: f32) -> vec2f {
    let step = max(length(vec2f(dpdx(middle), dpdy(middle))), 1e-6);
    return vec2f(middle, 1.0) / step;
}

@fragment
fn fs_flat(in: FlatOut) -> @location(0) vec4f {
    let d = inside(in.middle);
    if in.depth.y < 0.0 {
        discard;
    }
    var c = in.color;
    if own.size.x > 0.0 {
        let line = own.outline;
        let k = clamp(own.size.x * 0.5 * g.misc.z - d.x + 0.5, 0.0, 1.0) * smoothstep(3.0, 8.0, d.y);
        c = mix(c, line, k);
    } else {
        // The map shows between the cells; tiny ones would vanish.
        let gap = min(0.6 * g.misc.z, d.y * 0.06);
        c.a *= mix(1.0, clamp(d.x - gap + 0.5, 0.0, 1.0), smoothstep(3.0, 8.0, d.y));
    }
    return vec4f(haze(c.rgb, in.depth.x), c.a * own.opacity);
}

struct SolidOut {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
    // Far enough from the edge of a wall there is no line.
    @location(1) middle: f32,
    @location(2) depth: vec2f,
}

@vertex
fn vs_roof(@location(0) pos: vec3f, @location(1) color: vec4f, @location(2) raise: vec2f) -> SolidOut {
    let p = own.offset + pos.xy * own.scale;
    let at = bent(p, above(raise.x, raise.y * own.size.y));
    return SolidOut(at.clip, color, pos.z, vec2f(at.clip.w, bent(p, above(raise.x, 0.0)).seen));
}

// The same light as on buildings: from the north-west.
@vertex
fn vs_wall(@builtin(vertex_index) i: u32, @location(0) ab: vec4f, @location(1) raise: vec4f, @location(2) color: vec4f) -> SolidOut {
    let c = corner(i);
    let up = c.y * 0.5 + 0.5;
    let a = own.offset + ab.xy * own.scale;
    let b = own.offset + ab.zw * own.scale;
    let p = mix(a, b, c.x);
    let along = b - a;
    let out = vec2f(-along.y, along.x) / max(length(along), 1e-6);
    let foot = above(mix(raise.x, raise.y, c.x), 0.0);
    let top = above(raise.z, raise.w * own.size.y);
    let at = bent(p, mix(foot, top, up));
    let light = dot(out, normalize(vec2f(-0.45, -0.9))) * 0.5 + 0.5;
    let shade = mix(0.5, 0.9, light * light) * mix(0.8, 1.0, up);
    let away = g.globe.x <= 0.0 && dot(out, g.eye.xy - a) <= 0.0;
    return SolidOut(select(at.clip, NOWHERE, away), vec4f(color.rgb * shade, color.a), 1.0, vec2f(at.clip.w, bent(p, foot).seen));
}

@fragment
fn fs_solid(in: SolidOut) -> @location(0) vec4f {
    let d = inside(in.middle);
    if in.depth.y < 0.0 {
        discard;
    }
    // Neighbours of one height and colour must not melt together.
    let edge = (1.0 - clamp(d.x - g.misc.z + 0.5, 0.0, 1.0)) * smoothstep(3.0, 8.0, d.y) * step(in.middle, 0.999);
    return vec4f(haze(in.color.rgb * (1.0 - 0.3 * edge), in.depth.x), in.color.a * own.opacity);
}

// Only the depth: through a translucent column its own back must not show.
@fragment
fn fs_depth(in: SolidOut) -> @location(0) vec4f {
    if in.depth.y < 0.0 {
        discard;
    }
    return vec4f(0.0);
}
