// ------------------------------------------------------------- background --

struct BackOut {
    @builtin(position) clip: vec4f,
    @location(0) screen: vec2f,
}

@vertex
fn vs_back(@builtin(vertex_index) i: u32) -> BackOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return BackOut(vec4f(p * 2.0 - 1.0, 1.0, 1.0), vec2f(p.x, 1.0 - p.y) * g.screen.xy);
}

@fragment
fn fs_back(in: BackOut) -> @location(0) vec4f {
    let ray = sight(in.screen);
    // Around the raised ground of another body there is only space: where a valley is on the rim, too.
    if g.more.w > 0.5 && g.slices[0].y > 0.0 {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    // The ray has unit length along the view axis, so t is the depth.
    let t = select(1e6, -g.eye.z / ray.z, ray.z < -1e-3);
    let plane = haze(g.land.rgb, min(t, 1e6));
    if g.globe.x <= 0.0 {
        return vec4f(plane, 1.0);
    }
    let r = g.globe.y;
    let o = g.eye.xyz + vec3f(0.0, 0.0, r);
    let a = dot(ray, ray);
    let b = dot(o, ray);
    // Closest approach of the ray to the centre of the sphere.
    let near = sqrt(max(dot(o, o) - b * b / a, 0.0));
    let limb = near - r;
    let edge = max(fwidth(near), 1e-3);
    let height = length(o) - r;
    let glow = exp(-max(limb, 0.0) / (r * 0.045)) * 0.55 + exp(-max(limb, 0.0) / (r * 0.012)) * 0.35;
    // Other bodies have no air here, and no net below: that would turn with the frame.
    let own = 1.0 - step(0.5, g.more.w);
    let outer = mix(g.space.rgb, g.glow.rgb, clamp(glow, 0.0, 1.0) * g.glow.a * own);
    let disc = max(b * b - a * (dot(o, o) - r * r), 0.0);
    let n = (o + ray * (-b - sqrt(disc)) / a) / r;
    let sin_lat = clamp(g.misc.y * -n.y + g.misc.x * n.z, -1.0, 1.0);
    let lat = asin(sin_lat);
    let lon = atan2(n.x, g.misc.y * n.z - g.misc.x * -n.y) + g.more.y;
    let cell = PI / 12.0;
    let grid = abs(fract(vec2f(lon, lat) / cell - 0.5) - 0.5) * cell;
    // Width on the sphere: meridians converge towards the poles.
    let px = max(edge / r, 1e-6) / max(abs(dot(n, normalize(-ray))), 0.15);
    // Four of them meet in the pole, the others grow faint before they would run together.
    let quarter = abs(fract(lon / (PI / 2.0) - 0.5) - 0.5) * PI / 2.0;
    let high = smoothstep(1.4, 1.47, abs(lat));
    // asin loses its digits there.
    let across = select(cos(lat), length(vec2f(n.x, g.misc.y * n.z - g.misc.x * -n.y)), abs(lat) > 1.4);
    let apart = mix(1.0, smoothstep(5.0, 16.0, cell * across / px), high);
    let line = max(1.0 - grid.y / px, max((1.0 - grid.x * across / px) * apart, 1.0 - quarter * across / px));
    var ball = mix(g.land.rgb, g.graticule.rgb, clamp(line, 0.0, 1.0) * 0.9 * own);
    ball = mix(ball, g.cap.rgb, step(1.4844, lat) * own);
    let rim = 1.0 - clamp(-limb / (r * 0.12), 0.0, 1.0);
    ball = mix(ball, g.glow.rgb, rim * rim * 0.22 * g.glow.a * own);
    let globe = mix(ball, outer, clamp(limb / edge + 0.5, 0.0, 1.0));
    return vec4f(mix(plane, globe, g.globe.x), 1.0);
}
