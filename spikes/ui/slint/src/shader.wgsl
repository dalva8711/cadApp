// Viewport shaders for the Slint mock screen. Output target is Rgba8Unorm (not sRGB),
// so every fragment shader encodes linear -> sRGB itself.

struct U {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    eye: vec4<f32>,
    bg_top: vec4<f32>,
    bg_bottom: vec4<f32>,
    cube: vec4<f32>,
    grid: vec4<f32>,
    edge: vec4<f32>,
    params: vec4<f32>, // x = dark (0/1)
};
@group(0) @binding(0) var<uniform> u: U;

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// ---------------------------------------------------------------- background
struct BgOut { @builtin(position) pos: vec4<f32>, @location(0) t: f32 };

@vertex
fn vs_bg(@builtin(vertex_index) i: u32) -> BgOut {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var o: BgOut;
    o.pos = vec4<f32>(p[i], 1.0, 1.0);
    o.t = p[i].y * 0.5 + 0.5;
    return o;
}

@fragment
fn fs_bg(i: BgOut) -> @location(0) vec4<f32> {
    let c = mix(u.bg_bottom.rgb, u.bg_top.rgb, clamp(i.t, 0.0, 1.0));
    return vec4<f32>(to_srgb(c), 1.0);
}

// ---------------------------------------------------------------- ground grid
struct GOut { @builtin(position) pos: vec4<f32>, @location(0) w: vec3<f32> };

@vertex
fn vs_grid(@builtin(vertex_index) i: u32) -> GOut {
    var p = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
                                vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let w = vec3<f32>(p[i].x * 40.0, -1.0, p[i].y * 40.0);
    var o: GOut;
    o.pos = u.view_proj * vec4<f32>(w, 1.0);
    o.w = w;
    return o;
}

fn grid_line(coord: vec2<f32>, spacing: f32) -> f32 {
    let g = coord / spacing;
    let d = abs(fract(g - 0.5) - 0.5) / fwidth(g);
    return 1.0 - clamp(min(d.x, d.y), 0.0, 1.0);
}

@fragment
fn fs_grid(i: GOut) -> @location(0) vec4<f32> {
    let dist = length(i.w.xz);
    let fade = 1.0 - smoothstep(4.0, 16.0, dist);
    let minor = grid_line(i.w.xz, 0.5) * 0.35;
    let major = grid_line(i.w.xz, 2.5);
    let line = max(minor, major) * fade;
    // soft contact shadow under the cube
    let shadow = (1.0 - smoothstep(0.6, 2.4, dist)) * select(0.10, 0.22, u.params.x > 0.5);
    let base = mix(u.bg_bottom.rgb, u.bg_top.rgb, 0.35);
    var c = mix(base, u.grid.rgb, line * u.grid.a);
    c = c * (1.0 - shadow);
    // fade the plane itself into the background gradient toward the horizon
    let a = fade;
    return vec4<f32>(to_srgb(c), a);
}

// ---------------------------------------------------------------- cube
struct VIn { @location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) uv: vec2<f32> };
struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) w: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_cube(v: VIn) -> VOut {
    let w = u.model * vec4<f32>(v.pos, 1.0);
    var o: VOut;
    o.pos = u.view_proj * w;
    o.w = w.xyz;
    o.n = (u.model * vec4<f32>(v.nrm, 0.0)).xyz;
    o.uv = v.uv;
    return o;
}

@fragment
fn fs_cube(i: VOut) -> @location(0) vec4<f32> {
    let n = normalize(i.n);
    let v = normalize(u.eye.xyz - i.w);
    // soft studio lighting: hemisphere ambient + warm key + cool fill + gentle rim
    let sky = vec3<f32>(0.92, 0.95, 1.0);
    let ground = vec3<f32>(0.55, 0.52, 0.50);
    let hemi = mix(ground, sky, n.y * 0.5 + 0.5) * 0.42;
    let key_dir = normalize(vec3<f32>(0.5, 0.85, 0.35));
    let fill_dir = normalize(vec3<f32>(-0.7, 0.2, -0.4));
    let key = max(dot(n, key_dir), 0.0) * vec3<f32>(1.0, 0.97, 0.92) * 0.80;
    let fill = max(dot(n, fill_dir), 0.0) * vec3<f32>(0.75, 0.85, 1.0) * 0.18;
    let h = normalize(key_dir + v);
    let spec = pow(max(dot(n, h), 0.0), 48.0) * 0.18;
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.12;
    var c = u.cube.rgb * (hemi + key + fill) + vec3<f32>(spec + rim);
    // crisp, anti-aliased feature edges from the face-local uv
    let e = max(abs(i.uv.x), abs(i.uv.y));
    let fw = fwidth(e);
    let edge_mask = smoothstep(1.0 - 2.0 * fw, 1.0 - 0.5 * fw, e);
    c = mix(c, u.edge.rgb, edge_mask * u.edge.a);
    return vec4<f32>(to_srgb(c), 1.0);
}
