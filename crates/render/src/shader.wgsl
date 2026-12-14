struct Globals {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    // Material (linear RGB) and a [dark, 0, 0, 0] flag.
    base: vec4<f32>,
    flags: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) n_world: vec3<f32>,
};

@vertex
fn vs(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>) -> VOut {
    var o: VOut;
    o.pos = g.view_proj * vec4<f32>(pos, 1.0);
    o.n_world = normal;
    return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    let n_w = normalize(i.n_world);
    // View-space normal: the key and fill lights are fixed to the camera, so every orientation
    // is lit the same soft way while the model turns.
    let n = normalize((g.view * vec4<f32>(n_w, 0.0)).xyz);

    // Soft hemispheric ambient from the world up axis (Z), a camera-relative key from the upper
    // left, and a dim fill from the right. No speculars: calm, matte material.
    let dark = g.flags.x;
    let sky = mix(vec3<f32>(1.00, 1.00, 1.00), vec3<f32>(0.62, 0.66, 0.74), dark);
    let ground = mix(vec3<f32>(0.62, 0.60, 0.58), vec3<f32>(0.20, 0.20, 0.23), dark);
    let hemi = mix(ground, sky, n_w.z * 0.5 + 0.5);
    let key = max(dot(n, normalize(vec3<f32>(-0.45, 0.70, 0.55))), 0.0);
    let fill = max(dot(n, normalize(vec3<f32>(0.70, 0.10, 0.45))), 0.0);
    let light = 0.50 * hemi + 0.42 * key + 0.16 * fill;
    return vec4<f32>(g.base.rgb * light, 1.0);
}
