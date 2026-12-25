struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    params: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    ground_color: vec4<f32>,
    sun_dir_color: vec4<f32>,
    light_view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[idx];
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(p, 0.99999, 1.0);
    out.ndc = p;
    return out;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let mode = u32(cam.params.x + 0.5);
    if (mode == 4u) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (mode == 3u) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (mode == 2u) {
        return vec4<f32>(0.10, 0.11, 0.13, 1.0);
    }

    let far_clip = cam.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world_dir = normalize(far_clip.xyz / far_clip.w - cam.camera_pos.xyz);

    let y = clamp(world_dir.y, -1.0, 1.0);
    let upper = mix(cam.sky_horizon.rgb, cam.sky_zenith.rgb, pow(max(y, 0.0), 0.5));
    let lower = mix(cam.sky_horizon.rgb * 0.45, cam.ground_color.rgb, clamp(-y * 3.0, 0.0, 1.0));
    var col = select(lower, upper, y >= 0.0);

    let sun_dir = normalize(cam.sun_dir_color.xyz);
    let sun_cos = max(dot(world_dir, sun_dir), 0.0);
    col += vec3<f32>(1.0, 0.95, 0.85) * (pow(sun_cos, 600.0) * 3.0 + pow(sun_cos, 24.0) * 0.25);

    let mapped = aces_tonemap(col * cam.camera_pos.w);
    let srgb = pow(max(mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(srgb, 1.0);
}
