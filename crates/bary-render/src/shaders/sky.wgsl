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
    light_view_proj_near: mat4x4<f32>,
    spot_shadow_view_proj: mat4x4<f32>,
    spot_shadow_params: vec4<f32>,
    fog_params: vec4<f32>,
    fog_albedo: vec4<f32>,
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(0) @binding(7) var hdri_tex: texture_2d<f32>;
@group(0) @binding(8) var hdri_sampler: sampler;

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

fn agx_curve_1d_scalar(x25_in: f32) -> f32 {
    var tbl = array<f32, 23>(
        0.00000, 0.00814, 0.01773, 0.02914, 0.04354, 0.06090, 0.07903, 0.10555,
        0.13984, 0.18287, 0.23837, 0.31058, 0.40412, 0.51161, 0.61686, 0.70833,
        0.78577, 0.84625, 0.89479, 0.93620, 0.96856, 0.99790, 1.00000,
    );
    let u = clamp(x25_in * 32.0, 0.0, 22.0);
    let i0 = min(u32(u), 21u);
    return mix(tbl[i0], tbl[i0 + 1u], u - f32(i0));
}

fn agx_tonemap(val_in: vec3<f32>, punchy: bool) -> vec3<f32> {
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.6285, 0.1105, 0.0885),
        vec3<f32>(0.2785, 0.7785, 0.1880),
        vec3<f32>(0.0930, 0.1110, 0.7235),
    );
    let agx_outset = mat3x3<f32>(
        vec3<f32>( 1.6095, -0.1755, -0.1560),
        vec3<f32>(-0.4510,  1.2025, -0.2915),
        vec3<f32>(-0.1585, -0.0270,  1.4475),
    );
    var v = max(agx_mat * max(val_in, vec3<f32>(1e-6)), vec3<f32>(1e-6));
    var x25 = clamp((log2(v) + 12.47393) / 25.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if (punchy) {
        let t = clamp((vec3<f32>(0.3930) - x25) / 0.3930, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = clamp(x25 - 1.7115 * pow(t, vec3<f32>(2.1950)) * x25, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = pow(max(x25, vec3<f32>(0.0)), vec3<f32>(1.0937));
    }
    let y = vec3<f32>(agx_curve_1d_scalar(x25.r), agx_curve_1d_scalar(x25.g), agx_curve_1d_scalar(x25.b));
    return clamp(agx_outset * pow(max(y, vec3<f32>(0.0)), vec3<f32>(2.4)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn apply_tone_map(val_in: vec3<f32>, tm_mode: u32) -> vec3<f32> {
    if (tm_mode == 0u) {
        return agx_tonemap(val_in, true);
    }
    if (tm_mode == 1u) {
        return agx_tonemap(val_in, false);
    }
    let x = max(val_in, vec3<f32>(0.0));
    if (tm_mode == 2u) {
        return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return clamp(x / (x + vec3<f32>(1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_ch(c_in: f32) -> f32 {
    let c = clamp(c_in, 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, 12.92 * c, c <= 0.0031308);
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

    let near_clip = cam.inv_view_proj * vec4<f32>(in.ndc, 0.0, 1.0);
    let far_clip = cam.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let near_pt = near_clip.xyz / select(1.0, near_clip.w, abs(near_clip.w) > 1e-6);
    let far_pt = far_clip.xyz / select(1.0, far_clip.w, abs(far_clip.w) > 1e-6);
    let world_dir = normalize(far_pt - near_pt);

    let y = clamp(world_dir.y, -1.0, 1.0);
    let sky_model = u32(cam.sky_horizon.w + 0.5);
    var col: vec3<f32>;
    if (cam.sun_dir_color.w > 0.5) {
        let u = fract(atan2(world_dir.z, world_dir.x) / 6.28318530718 + 0.5);
        let v = clamp(acos(y) * 0.31830988618, 0.0, 1.0);
        col = max(textureSampleLevel(hdri_tex, hdri_sampler, vec2<f32>(u, v), 0.0).rgb, vec3<f32>(0.0))
            * max(cam.params.y, 0.1);
    } else if (sky_model == 4u) {
        col = cam.ground_color.rgb * 0.04;
    } else if (sky_model == 2u) {
        let base_dome = mix(cam.ground_color.rgb, cam.sky_horizon.rgb, smoothstep(-0.3, 0.4, y));
        let top_band = smoothstep(0.68, 0.96, y) * cam.sky_zenith.rgb * 1.25;
        let side_rim = exp(-abs(y - 0.18) * 14.0) * cam.sky_horizon.rgb * 0.35;
        col = (base_dome + top_band + side_rim) * max(cam.params.y, 0.05);
    } else if (sky_model == 3u) {
        let night = mix(cam.sky_horizon.rgb, cam.sky_zenith.rgb, pow(max(y, 0.0), 0.42));
        let low = mix(cam.sky_horizon.rgb * 0.35, cam.ground_color.rgb, clamp(-y * 3.0, 0.0, 1.0));
        let haze = exp(-abs(y) * 9.0) * vec3<f32>(0.24, 0.08, 0.22);
        col = (select(low, night, y >= 0.0) + haze) * max(cam.params.y, 0.12);
    } else {
        let upper = mix(cam.sky_horizon.rgb, cam.sky_zenith.rgb, pow(max(y, 0.0), 0.5));
        let lower = mix(cam.sky_horizon.rgb * 0.45, cam.ground_color.rgb, clamp(-y * 3.0, 0.0, 1.0));
        col = select(lower, upper, y >= 0.0);
        let sun_dir = normalize(cam.sun_dir_color.xyz);
        let sun_cos = max(dot(world_dir, sun_dir), 0.0);
        col += vec3<f32>(1.0, 0.95, 0.85) * (pow(sun_cos, 600.0) * 3.0 + pow(sun_cos, 24.0) * 0.25);
    }

    // Seamless analytical infinite-distance height fog + Henyey-Greenstein sun aureole on sky horizon
    let fog_density = max(cam.fog_params.x, 0.0);
    if (fog_density > 1e-5) {
        let k = max(cam.fog_params.y, 0.0);
        let y0 = max(cam.camera_pos.y, 0.0);
        let base_exp = exp(-k * y0);
        var tau: f32;
        if (k > 1e-4 && y > 1e-4) {
            tau = clamp(fog_density * base_exp / max(k * y, 1e-4), 0.0, 12.0);
        } else {
            tau = clamp(fog_density * 120.0 * base_exp, 0.0, 12.0);
        }
        let transmittance = exp(-tau);
        let g = clamp(cam.fog_params.z, -0.9, 0.9);
        let sun_dir = normalize(cam.sun_dir_color.xyz);
        let cos_t = clamp(dot(world_dir, sun_dir), -1.0, 1.0);
        let denom = max(1.0 + g * g - 2.0 * g * cos_t, 0.05);
        let hg = min((1.0 - g * g) / (12.5663706144 * pow(denom, 1.5)), 4.0);
        let fog_alb = max(cam.fog_albedo.rgb, vec3<f32>(0.0));
        let amb_lum = max(dot(max(cam.sky_horizon.rgb, col), vec3<f32>(0.2126, 0.7152, 0.0722)), 0.25);
        let horizon_scatter = mix(vec3<f32>(amb_lum), max(cam.sky_horizon.rgb, col * 0.5), 0.5) * max(cam.params.y, 0.25);
        let sun_scatter = vec3<f32>(1.0, 0.95, 0.88) * hg * 0.65;
        let in_scatter = max((horizon_scatter + sun_scatter) * fog_alb, vec3<f32>(0.0));
        col = col * transmittance + in_scatter * (1.0 - transmittance);
    }

    let tm_mode = u32(max(cam.ground_color.w, 0.0) + 0.5);
    let mapped = apply_tone_map(col * max(cam.camera_pos.w, 0.0), tm_mode);
    let srgb = vec3<f32>(linear_to_srgb_ch(mapped.r), linear_to_srgb_ch(mapped.g), linear_to_srgb_ch(mapped.b));
    return vec4<f32>(srgb, 1.0);
}
