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
    @location(0) near_point: vec3<f32>,
    @location(1) far_point: vec3<f32>,
};

fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
    let p = cam.inv_view_proj * vec4<f32>(ndc, z, 1.0);
    return p.xyz / p.w;
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    let ndc = quad[idx];
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.near_point = unproject(ndc, 0.0);
    out.far_point = unproject(ndc, 1.0);
    return out;
}

struct FragOutput {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

fn grid_line(coord: vec2<f32>, scale: f32) -> f32 {
    let p = coord * scale;
    let deriv = fwidth(p);
    let grid = abs(fract(p - 0.5) - 0.5) / max(deriv, vec2<f32>(1e-4));
    let line = min(grid.x, grid.y);
    return 1.0 - min(line, 1.0);
}

@fragment
fn fs_main(in: VertexOutput) -> FragOutput {
    let denom = in.far_point.y - in.near_point.y;
    if (abs(denom) < 1e-6) {
        discard;
    }
    let t = -in.near_point.y / denom;
    if (t <= 0.0) {
        discard;
    }
    let world_p = in.near_point + t * (in.far_point - in.near_point);
    let clip = cam.view_proj * vec4<f32>(world_p, 1.0);
    let depth = clip.z / clip.w;
    if (depth < 0.0 || depth > 1.0) {
        discard;
    }

    let dist = length(world_p.xz - cam.camera_pos.xz);
    let fade = clamp(1.0 - dist / 45.0, 0.0, 1.0);
    let minor = grid_line(world_p.xz, 1.0);
    let major = grid_line(world_p.xz, 0.1);

    var col = vec3<f32>(0.36, 0.38, 0.42);
    var alpha = max(minor * 0.24, major * 0.50);

    // X axis (red) & Z axis (blue)
    let deriv = fwidth(world_p.xz);
    if (abs(world_p.z) < max(deriv.y * 1.4, 0.015)) {
        col = vec3<f32>(0.90, 0.26, 0.28);
        alpha = max(alpha, 0.85);
    } else if (abs(world_p.x) < max(deriv.x * 1.4, 0.015)) {
        col = vec3<f32>(0.24, 0.52, 0.94);
        alpha = max(alpha, 0.85);
    }

    alpha *= fade * fade;
    if (alpha < 0.01) {
        discard;
    }

    var out: FragOutput;
    out.color = vec4<f32>(col, alpha);
    // Slight negative depth bias prevents Z-fighting with y=0 studio floor planes
    out.depth = max(depth - 0.00005, 0.0);
    return out;
}
