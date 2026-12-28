struct Own {
    offset: vec2f,
    scale: f32,
    opacity: f32,
    outline: vec4f,
    // Width of the outline; way between two lights, worlds; how far those in the middle between them have come up;
    // 1: nothing moves.
    size: vec4f,
    // Where the lights are, by the speed of a line.
    phases: array<vec4f, 4>,
}

@group(2) @binding(0) var<uniform> own: Own;

struct Out {
    @builtin(position) clip: vec4f,
    // Pixels from the middle; the same way as the lights go, in worlds; seen or behind the globe; depth.
    @location(0) at: vec4f,
    @location(1) @interpolate(flat, either) color: vec4f,
    // Half the width, half of the band, whole way, phase of the lights; negative: the line stands still.
    @location(2) @interpolate(flat, either) line: vec4f,
}

const TAIL: f32 = 3.0;

@vertex
fn vs_flow(
    @builtin(vertex_index) i: u32,
    @location(0) before: vec4f, @location(1) before_more: vec4f,
    @location(2) a: vec4f, @location(3) a_more: vec4f, @location(4) color: vec4f, @location(5) kind: vec4f,
    @location(6) b: vec4f, @location(7) b_more: vec4f,
    @location(8) after: vec4f, @location(9) after_more: vec4f,
) -> Out {
    // Points of all lines are one list: between two lines there is nothing.
    if a_more.w != b_more.w || a.w == b.w {
        return Out(NOWHERE, vec4f(0.0), vec4f(0.0), vec4f(0.0));
    }
    let c = corner(i);
    let p = bent(own.offset + a.xy * own.scale, above(a_more.x, a.z));
    let q = bent(own.offset + b.xy * own.scale, above(b_more.x, b.z));
    var start = bent(own.offset + before.xy * own.scale, above(before_more.x, before.z)).clip;
    var to = bent(own.offset + after.xy * own.scale, above(after_more.x, after.z)).clip;
    if before_more.w != a_more.w {
        start.w = -1.0;
    }
    if after_more.w != b_more.w {
        to.w = -1.0;
    }
    let half = a_more.y * 0.5;
    let level = u32(kind.x * 255.0 + 0.5);
    let still = own.size.w > 0.0 || level == 0u;
    // Room for the glow or for the arrow.
    let reach = select(half * 3.0 + 4.0, half + 6.0, still) + own.size.x;
    let s = band(p.clip, q.clip, start, to, c, reach);
    var phase = -1.0;
    if !still {
        phase = own.phases[level / 4u][level % 4u] + kind.y;
    }
    return Out(
        s.clip,
        vec4f(s.across, mix(a.w, b.w, s.along), mix(p.seen, q.seen, s.along), s.clip.w),
        color,
        vec4f(half, reach, a_more.z, phase),
    );
}

@fragment
fn fs_flow(in: Out) -> @location(0) vec4f {
    let texel = max(length(vec2f(dpdx(in.at.y), dpdy(in.at.y))) * g.misc.z, 1e-12);
    if in.at.z <= 0.0 {
        discard;
    }
    let d = abs(in.at.x);
    let ratio = g.misc.z;
    let half = in.line.x;
    let core = clamp((half - d) * ratio + 0.5, 0.0, 1.0);
    let casing = clamp((half + own.size.x - d) * ratio + 0.5, 0.0, 1.0) * step(0.01, own.size.x);
    let dark = g.more.z;
    let period = own.size.y;
    var light = 0.0;
    var glow = 0.0;
    var alpha = core;
    if in.line.w >= 0.0 {
        // Twice the period: every other light fades in as the map comes closer.
        let c = fract(in.at.y / (2.0 * period) - in.line.w) * 2.0;
        let k = fract(c);
        let there = select(1.0, own.size.z, c >= 1.0);
        light = pow(k, TAIL) * (1.0 - smoothstep(0.96, 1.0, k)) * there;
        let away = max(d - half, 0.0) / (in.line.y - half);
        glow = light * exp(-away * away * 5.0) * (1.0 - smoothstep(0.7, 1.0, away)) * 0.6 * dark;
        alpha = core * mix(mix(0.5, 0.3, dark), 1.0, light);
    } else {
        // An arrow instead of the motion: in the middle of a short line, otherwise again and again.
        let whole = in.line.z;
        var x = in.at.y - whole * 0.5;
        if whole > 3.0 * period {
            x = (fract(in.at.y / period) - 0.5) * period;
        }
        let wide = half + 4.0;
        let long = wide * 2.0;
        let t = 0.5 - x / texel / long;
        let head = clamp((wide * t - d) * ratio * 0.9 + 0.5, 0.0, 1.0) * clamp((1.0 - t) * long * ratio + 0.5, 0.0, 1.0) * clamp(t * long * ratio + 0.5, 0.0, 1.0);
        alpha = max(core * 0.75, head);
    }
    let bright = mix(in.color.rgb, vec3f(1.0), 0.7 * light * light * core * dark);
    let own_part = max(alpha, glow) * in.color.a;
    let below = casing * own.outline.a * (1.0 - alpha * in.color.a);
    let a = own_part + below;
    let rgb = haze(bright, in.at.w) * own_part + haze(own.outline.rgb, in.at.w) * below;
    let k = own.opacity * clear(in.at.w);
    // On a dark map light is added to what it falls on.
    return vec4f(rgb * k, a * k * (1.0 - 0.5 * light * dark));
}
