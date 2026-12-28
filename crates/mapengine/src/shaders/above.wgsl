// ------------------------------------ what stands above the ground --
// Shared by the effects that draw data of the application, before their own text.

struct Bent {
    clip: vec4f,
    // > 0 when the globe does not hide it, pixels.
    seen: f32,
}

// place() for something high: over the horizon it is seen for longer than its foot.
fn bent(p: vec2f, h: f32) -> Bent {
    let at = place(p, h);
    if g.globe.x < 1.0 {
        return Bent(at.clip, at.facing * g.eye.w);
    }
    let lon = p.x / g.globe.z * TAU;
    let t = PI * (1.0 - 2.0 * (g.globe.w + p.y / g.globe.z));
    let s = tanh(t);
    let c = 1.0 / cosh(t);
    let n = vec3f(c * sin(lon), -(g.misc.y * s - g.misc.x * c * cos(lon)), g.misc.x * s + g.misc.y * c * cos(lon));
    let r = g.globe.y;
    let v = n * (r + h);
    let eye = g.eye.xyz + vec3f(0.0, 0.0, r);
    let d = length(eye);
    // Along the way to the eye, and away from it: behind the edge of the globe there is a cone of shadow.
    let near = dot(v, eye) / d;
    let side = sqrt(max(dot(v, v) - near * near, 0.0));
    return Bent(at.clip, max(near - r * r / d, side - (d - near) * r / sqrt(d * d - r * r)));
}

// Pixels over the plane of the centre: `floor` metres above the sea, `metres` above that.
fn above(floor: f32, metres: f32) -> f32 {
    return (floor - g.relief.x) * g.relief.y + metres * g.more.x;
}

// What is left of a translucent colour in the distance.
fn clear(w: f32) -> f32 {
    if g.flat_map.w > 0.0 {
        return 1.0;
    }
    return 1.0 - smoothstep(FAR * 0.55, FAR * 0.98, w / g.eye.w) * (1.0 - g.globe.x);
}

// A band of constant width on the screen between two places, for a corner of its quad.
struct Band {
    clip: vec4f,
    // Pixels from the middle.
    across: f32,
    // Where along it, 0..1: it may begin behind the eye.
    along: f32,
}

fn band(a: vec4f, b: vec4f, before: vec4f, after: vec4f, c: vec2f, reach: f32) -> Band {
    let near = g.eye.w * 0.03;
    if a.w < near && b.w < near {
        return Band(NOWHERE, 0.0, 0.0);
    }
    var start = 0.0;
    var to = 1.0;
    if a.w < near {
        start = (near - a.w) / (b.w - a.w);
    }
    if b.w < near {
        to = (near - a.w) / (b.w - a.w);
    }
    let half = g.screen.xy * 0.5;
    let p = mix(a, b, start);
    let q = mix(a, b, to);
    let way = q.xy / q.w * half - p.xy / p.w * half;
    let long = length(way);
    let dir = select(vec2f(1.0, 0.0), way / max(long, 1e-6), long > 1e-4);
    let other = select(before, after, c.x > 0.5);
    let end = select(p, q, c.x > 0.5);
    var turn = dir;
    if other.w >= near {
        let leg = (end.xy / end.w - other.xy / other.w) * half * select(1.0, -1.0, c.x > 0.5);
        let n = length(leg);
        // Sharp corners are left open: their point would fly away.
        if n > 1e-3 && dot(leg / n, dir) > 0.0 {
            turn = normalize(leg / n + dir);
        }
    }
    let side = vec2f(-turn.y, turn.x) / dot(turn, dir);
    let at = end.xy + side * c.y * reach / half * end.w;
    return Band(vec4f(at, end.zw), c.y * reach, mix(start, to, c.x));
}
