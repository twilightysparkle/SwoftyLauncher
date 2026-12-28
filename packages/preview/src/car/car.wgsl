struct Scene {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    paint: vec4<f32>,
    accent: vec4<f32>,
    tyre: vec4<f32>,
    // reveal, focus, mirror, light turn
    show: vec4<f32>,
    scale: vec4<f32>,
    wheels: array<vec4<f32>, 4>,
    parts: array<mat4x4<f32>, 14>,
    glow: array<vec4<f32>, 14>,
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var shade_map: texture_2d<f32>;
@group(0) @binding(2) var shade_sampler: sampler;

struct Point {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(perspective, centroid) world: vec3<f32>,
    @location(1) @interpolate(perspective, centroid) normal: vec3<f32>,
    @location(2) @interpolate(perspective, centroid) shade: f32,
    @location(3) @interpolate(flat) ids: vec2<u32>,
    @location(4) @interpolate(perspective, centroid) local: vec3<f32>,
}

fn place(v: vec3<u32>, mirror: bool) -> Point {
    let xy = unpack2x16snorm(v.x);
    let zw = unpack2x16snorm(v.y);
    let ids = vec2<u32>((v.y >> 16u) & 255u, v.y >> 24u);
    let n = unpack4x8snorm(v.z);
    let local = vec3<f32>(xy, zw.x) * scene.scale.x;
    let m = scene.parts[ids.x];
    var world = (m * vec4<f32>(local, 1.0)).xyz;
    var normal = (m * vec4<f32>(n.xyz, 0.0)).xyz;
    if mirror {
        world.z = -world.z - 0.04;
        normal.z = -normal.z;
    }
    var out: Point;
    out.clip = scene.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = normal;
    out.shade = f32(v.z >> 24u) / 255.0;
    out.ids = ids;
    out.local = local;
    return out;
}

@vertex
fn car_vertex(@location(0) v: vec3<u32>) -> Point {
    return place(v, false);
}

@vertex
fn mirror_vertex(@location(0) v: vec3<u32>) -> Point {
    return place(v, true);
}

fn box_light(d: vec3<f32>, dir: vec3<f32>, up: vec3<f32>, size: vec2<f32>, soft: f32) -> f32 {
    let f = dot(d, dir);
    if f <= 0.05 {
        return 0.0;
    }
    let side = normalize(cross(up, dir));
    let q = vec2<f32>(dot(d, side), dot(d, cross(dir, side))) / f;
    let e = smoothstep(size + soft, size - soft, abs(q));
    return e.x * e.y;
}

// The studio: a long light over the car, a tall one each side and a low glow at the horizon.
fn studio(r: vec3<f32>, rough: f32) -> vec3<f32> {
    let a = scene.show.w;
    let d = vec3<f32>(r.x * cos(a) - r.y * sin(a), r.x * sin(a) + r.y * cos(a), r.z);
    let soft = 0.03 + rough * 0.9;
    let dim = 1.0 / (1.0 + rough * 2.4);
    var c = mix(vec3<f32>(0.012, 0.014, 0.02), vec3<f32>(0.10, 0.12, 0.16), smoothstep(-0.25, 0.9, d.z));
    let y = vec3<f32>(0.0, 1.0, 0.0);
    c += vec3<f32>(1.0, 0.98, 0.95) * 3.4 * dim * box_light(d, vec3<f32>(0.0, 0.0, 1.0), y, vec2<f32>(0.26, 2.6), soft);
    c += vec3<f32>(0.80, 0.90, 1.0) * 1.7 * dim * box_light(d, normalize(vec3<f32>(1.0, 0.1, 0.42)), vec3<f32>(0.0, 0.0, 1.0), vec2<f32>(1.5, 0.16), soft);
    c += vec3<f32>(1.0, 0.92, 0.84) * 1.3 * dim * box_light(d, normalize(vec3<f32>(-1.0, -0.2, 0.5)), vec3<f32>(0.0, 0.0, 1.0), vec2<f32>(1.3, 0.13), soft);
    c += scene.accent.rgb * 0.22 * dim * box_light(d, normalize(vec3<f32>(0.1, 1.0, 0.25)), vec3<f32>(0.0, 0.0, 1.0), vec2<f32>(0.9, 0.3), soft);
    return c;
}

fn tone(c: vec3<f32>) -> vec3<f32> {
    let x = c * 1.05;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn surface(p: Point) -> vec4<f32> {
    let v = normalize(scene.eye.xyz - p.world);
    var n = normalize(p.normal);
    if dot(n, v) < 0.0 {
        n = -n;
    }
    let r = reflect(-v, n);
    let ao = p.shade * p.shade;
    var base = vec3<f32>(0.02);
    var rough = 0.5;
    var spec = 0.04;
    let w = scene.wheels[min(max(p.ids.x, 3u) - 3u, 3u)].xyz;
    let d = length(p.local.yz - w.yz);
    let edge = fwidth(d);
    switch p.ids.y {
        case 0u: { base = scene.paint.rgb; rough = 0.02; spec = 0.05; }
        case 1u: { base = vec3<f32>(0.012, 0.013, 0.015); rough = 0.16; spec = 0.05; }
        case 2u: { base = vec3<f32>(0.013); rough = 0.75; spec = 0.03; }
        case 3u: {
            base = vec3<f32>(0.011);
            rough = 0.5;
            let ring = smoothstep(0.236 - edge, 0.236 + edge, d) * (1.0 - smoothstep(0.252 - edge, 0.252 + edge, d));
            let a = atan2(p.local.z - w.z, p.local.y - w.y);
            let gap = smoothstep(0.30, 0.34, abs(abs(a) - 1.5708));
            base = mix(base, scene.tyre.rgb, ring * gap * scene.tyre.a);
        }
        case 4u: { base = vec3<f32>(0.035, 0.036, 0.04); rough = 0.22; spec = 0.35; }
        case 6u: { base = vec3<f32>(0.005); rough = 0.01; spec = 0.12; }
        case 7u: { base = vec3<f32>(0.16, 0.15, 0.14); rough = 0.3; spec = 0.5; }
        default: { base = vec3<f32>(0.008); rough = 0.6; spec = 0.03; }
    }
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let f = spec + (max(1.0 - rough, spec) - spec) * pow(1.0 - max(nv, 0.22), 5.0);
    let sky = studio(n, 1.0) * 1.7 + 0.05;
    let key = max(dot(n, normalize(vec3<f32>(0.35, -0.55, 0.85))), 0.0) * 1.25;
    var c = base * (sky + key) * ao + studio(r, rough) * f * mix(ao, 1.0, 0.25);
    let g = scene.glow[p.ids.x].x;
    let focus = scene.show.y;
    let rim = pow(1.0 - max(nv, 0.08), 2.2);
    let ghost = c * 0.22 + vec3<f32>(0.16, 0.24, 0.34) * rim * 0.7 * ao;
    c = mix(c, ghost, focus * (1.0 - g));
    c += scene.accent.rgb * g * focus * (0.05 + 0.55 * rim) * mix(0.4, 1.0, ao);
    return vec4<f32>(c, 1.0);
}

fn sweep(p: Point, c: vec3<f32>) -> vec3<f32> {
    let edge = mix(-3.6, 2.4, scene.show.x);
    let d = edge - p.local.y;
    if d < 0.0 {
        discard;
    }
    return c + scene.accent.rgb * 3.0 * exp(-d * 9.0) * (1.0 - smoothstep(0.92, 1.0, scene.show.x));
}

@fragment
fn car_fragment(p: Point) -> @location(0) vec4<f32> {
    let c = surface(p);
    return vec4<f32>(tone(sweep(p, c.rgb)), 1.0);
}

@fragment
fn mirror_fragment(p: Point) -> @location(0) vec4<f32> {
    let c = surface(p);
    let near = exp(p.world.z * 3.4) * 0.34;
    let a = near * smoothstep(3.6, 1.6, length(p.world.xy - vec2<f32>(0.0, -0.55)) * 0.75);
    return vec4<f32>(tone(sweep(p, c.rgb)) * a, a);
}

// The chosen parts again, over whatever hides them: an x-ray.
@fragment
fn xray_fragment(p: Point) -> @location(0) vec4<f32> {
    let g = scene.glow[p.ids.x].x * scene.show.y;
    if g < 0.01 {
        discard;
    }
    let v = normalize(scene.eye.xyz - p.world);
    let n = normalize(p.normal);
    let nv = abs(dot(n, v));
    let rim = pow(1.0 - nv, 1.6);
    if p.ids.y == 7u {
        let lit = 0.25 + 0.75 * max(dot(n, normalize(vec3<f32>(0.35, -0.55, 0.85))), 0.0);
        let c = scene.accent.rgb * (0.42 * lit + 0.6 * rim) + studio(reflect(-v, n), 0.25) * 0.05;
        let a = g * 0.9;
        return vec4<f32>(tone(c) * a, a);
    }
    let a = g * rim * 0.42;
    return vec4<f32>(tone(scene.accent.rgb * 1.3) * a, a * 0.5);
}

struct Floor {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(perspective, centroid) at: vec2<f32>,
}

@vertex
fn floor_vertex(@builtin(vertex_index) i: u32) -> Floor {
    let q = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let at = q * vec2<f32>(5.5, 6.5) + vec2<f32>(0.0, -0.55);
    var out: Floor;
    out.clip = scene.view_proj * vec4<f32>(at, -0.02, 1.0);
    out.at = at;
    return out;
}

@fragment
fn floor_fragment(p: Floor) -> @location(0) vec4<f32> {
    let uv = (p.at - vec2<f32>(0.0, -0.55)) / vec2<f32>(4.4, 7.2) + 0.5;
    let inside = step(0.0, min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y)));
    let seen = mix(1.0, textureSampleLevel(shade_map, shade_sampler, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r, inside);
    let shown = smoothstep(0.0, 0.6, scene.show.x);
    let far = length((p.at - vec2<f32>(0.0, -0.55)) / vec2<f32>(3.6, 5.2));
    let fade = 1.0 - smoothstep(0.25, 1.0, far);
    let dark = (1.0 - seen) * 0.85 * shown;
    let g = abs(fract(p.at / 0.5 - 0.5) - 0.5) / fwidth(p.at / 0.5);
    let lines = (1.0 - min(min(g.x, g.y), 1.0)) * 0.035 * fade * seen;
    let pool = 0.030 * fade * seen;
    let c = vec3<f32>(0.75, 0.85, 1.0) * (lines + pool);
    return vec4<f32>(c, dark * fade);
}
