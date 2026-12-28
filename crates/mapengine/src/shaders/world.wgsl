// A whole world as a ball in space: its picture from afar, lit by the Sun.

struct Ball {
    // Centre and radius in CSS pixels of the screen, opacity.
    at: vec4f,
    // Axes of the picture in those of the world: to the right, up, to the eye.
    right: vec4f,
    up: vec4f,
    // w: its radius as a part of the distance to the eye.
    out: vec4f,
    // Direction to the Sun, same axes; share of an even light.
    sun: vec4f,
    // Level of detail, light of the night, strength of the air, share of the guest.
    more: vec4f,
    // The guest: the same world as another map shows it, seen along these axes from as near as the last number says.
    guest_right: vec4f,
    guest_up: vec4f,
    guest_out: vec4f,
    // Half of the side of its picture, in radii of the globe on it.
    guest: vec4f,
}

@group(2) @binding(0) var<uniform> ball: Ball;
@group(2) @binding(1) var face: texture_2d<f32>;
@group(2) @binding(2) var smoothly: sampler;
@group(2) @binding(3) var visit: texture_2d<f32>;

struct BallOut {
    @builtin(position) clip: vec4f,
    // In its radii from its centre, up is positive.
    @location(0) at: vec2f,
}

@vertex
fn vs_ball(@builtin(vertex_index) i: u32) -> BallOut {
    let c = (corner(i) * vec2f(2.0, 1.0) - vec2f(1.0, 0.0)) * (1.0 + 2.0 / ball.at.z);
    let s = ball.at.xy + vec2f(c.x, -c.y) * ball.at.z;
    return BallOut(vec4f(s.x / g.screen.x * 2.0 - 1.0, 1.0 - s.y / g.screen.y * 2.0, 0.5, 1.0), c);
}

@fragment
fn fs_ball(in: BallOut) -> @location(0) vec4f {
    let r = length(in.at);
    let disc = clamp((1.0 - r) / max(fwidth(r), 1e-5) + 0.5, 0.0, 1.0);
    // Where the ray from the eye meets the ball of radius 1; near = 0 is an eye without an end of distance.
    let near = ball.out.w;
    let q = 1.0 / sqrt(1.0 - near * near);
    let t = near * q;
    let k = min(r, 1.0);
    let kk = k * k;
    let whole = 1.0 + kk * t * t;
    let z = (kk * q * t + sqrt(max(kk * kk * q * q * t * t - whole * (kk * q * q - 1.0), 0.0))) / whole;
    let flat_part = in.at * (k / max(r, 1e-6)) * (q - t * z);
    let n = normalize(ball.right.xyz * flat_part.x + ball.up.xyz * flat_part.y + ball.out.xyz * z);
    let uv = vec2f(atan2(n.y, n.x) / 6.283185307 + 0.5, acos(clamp(n.z, -1.0, 1.0)) / 3.141592654);
    var color = textureSampleLevel(face, smoothly, uv, ball.more.x).rgb;
    // Air over all of it, the most at the edge.
    color += (vec3f(0.02, 0.05, 0.10) + vec3f(0.18, 0.37, 0.75) * pow(1.0 - max(z, 0.0), 3.0)) * ball.more.z;
    let light = pow(max(dot(n, ball.sun.xyz), 0.0), 1.0 / 2.2);
    let shown = mix(max(light, ball.more.y), 1.0, ball.sun.w);
    color *= shown;
    // The picture of the guest shows only its own side; at its rim it says little.
    let c = vec3f(dot(n, ball.guest_right.xyz), dot(n, ball.guest_up.xyz), dot(n, ball.guest_out.xyz));
    let gn = ball.guest_out.w;
    let spot = c.xy * sqrt(1.0 - gn * gn) / max(1.0 - gn * c.z, 0.05);
    // Texels of its picture under a pixel here.
    let wide = 2.0 * ball.guest.x * ball.at.z * g.misc.z;
    let level = max(log2(f32(textureDimensions(visit).x) / wide), 0.0);
    let other = textureSampleLevel(visit, smoothly, vec2f(0.5) + vec2f(spot.x, -spot.y) / (2.0 * ball.guest.x), level).rgb;
    let part = ball.more.w * mix(smoothstep(gn, gn + 0.3, c.z), 1.0, smoothstep(0.7, 1.0, ball.more.w) * step(gn, c.z + 1e-3));
    return vec4f(mix(color, other, part), disc * ball.at.w);
}
